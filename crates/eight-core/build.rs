// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

use std::path::{Path, PathBuf};
use std::{env, fs};

use diffy::patch_set::{ParseOptions, PatchSet};

/// What the engine's build reads of FSVR.
const FSVR_PARTS: [&str; 8] = [
    "CMakeLists.txt",
    "LICENSE",
    "NOTICE.md",
    "src",
    "synp",
    "tests",
    "tools",
    "hollow/cmake",
];

/// Writes a file only if it changes, so that `CMake` builds nothing twice.
fn write(path: &Path, content: &[u8]) {
    if fs::read(path).is_ok_and(|old| old == content) {
        return;
    }
    let folder = path.parent().expect("every file is in a folder");
    fs::create_dir_all(folder).expect("OUT_DIR can be written");
    fs::write(path, content).expect("OUT_DIR can be written");
}

fn copy(from: &Path, to: &Path, changed: &[PathBuf]) {
    if from.is_dir() {
        for entry in fs::read_dir(from).expect("vendor/FSVR can be read") {
            let name = entry.expect("vendor/FSVR can be read").file_name();
            if name != ".git" {
                copy(&from.join(&name), &to.join(&name), changed);
            }
        }
    } else if !changed.iter().any(|path| path == to) {
        write(to, &fs::read(from).expect("vendor/FSVR can be read"));
    }
}

/// FSVR with our changes, `patches/fsvr-xmod.patch`. The submodule stays as upstream has it.
fn patched(fsvr: &Path, patch: &Path, to: &Path) {
    // Git may have checked either out with the line ends of Windows.
    let text = |path: &Path| {
        let text = fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        text.replace("\r\n", "\n")
    };
    let patch = text(patch);
    let mut changed = Vec::new();
    for file in PatchSet::parse(&patch, ParseOptions::gitdiff()) {
        let file = file.expect("patches/fsvr-xmod.patch is a git diff");
        let operation = file.operation().strip_prefix(1);
        let (old, name) = match &operation {
            diffy::patch_set::FileOperation::Create(name) => (String::new(), name),
            diffy::patch_set::FileOperation::Modify { modified, .. } => {
                (text(&fsvr.join(&**modified)), modified)
            }
            other => panic!("patches/fsvr-xmod.patch: {other:?} is not supported"),
        };
        let hunks = file.patch().as_text().expect("the patch has text only");
        let new = diffy::apply(&old, hunks)
            .unwrap_or_else(|e| panic!("vendor/FSVR/{name} is not what the patch is for: {e}"));
        let written = to.join(&**name);
        write(&written, new.as_bytes());
        changed.push(written);
    }
    for part in FSVR_PARTS {
        copy(&fsvr.join(part), &to.join(part), &changed);
    }
}

fn main() {
    let manifest_dir = PathBuf::from(
        env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is always set by Cargo"),
    );
    let fsvr_dir = manifest_dir
        .join("../../vendor/FSVR")
        .canonicalize()
        .expect("vendor/FSVR submodule missing — run `git submodule update --init --recursive`");
    // On Windows, canonicalize returns a `\\?\` path, which CMake doesn't take.
    let fsvr_dir = match fsvr_dir.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => fsvr_dir,
    };

    println!("cargo:rerun-if-changed=cpp/fsvr_c_api.h");
    println!("cargo:rerun-if-changed=cpp/fsvr_c_api.cpp");
    println!("cargo:rerun-if-changed=patches");
    for part in FSVR_PARTS {
        println!("cargo:rerun-if-changed={}", fsvr_dir.join(part).display());
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR is always set by Cargo"));
    let patch = manifest_dir.join("patches/fsvr-xmod.patch");
    let source = out_dir.join("FSVR");
    patched(&fsvr_dir, &patch, &source);
    let fsvr_dir = source;

    // Build upstream FSVR static engine libraries (`fsvrLib`, `vop3host`, `synp`) via CMake.
    // Force single native architecture on macOS so Rust host linkage matches cleanly.
    let mut cfg = cmake::Config::new(&fsvr_dir);
    cfg.profile("Release")
        .define("FSVR_BUILD_PLUGIN", "OFF")
        .define("FSVR_MATH", "LUT")
        .build_target("fsvrLib");

    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The cmake crate replaces these on MSVC and leaves out the optimization, which makes the
        // engine slower than real time.
        for var in ["CMAKE_C_FLAGS_RELEASE", "CMAKE_CXX_FLAGS_RELEASE"] {
            cfg.define(var, "/O2 /Ob2 /DNDEBUG");
        }
    }
    if target_os == "macos" {
        let osx_arch = match target_arch.as_str() {
            "aarch64" => "arm64",
            "x86_64" => "x86_64",
            other => other,
        };
        cfg.define("CMAKE_OSX_ARCHITECTURES", osx_arch);
        cfg.define("CMAKE_OSX_DEPLOYMENT_TARGET", "11.0");
    }

    let dst = cfg.build();
    let build_dir = dst.join("build");

    // Compile our thin C ABI wrapper around `fsvr::Device`.
    let mut bridge = cc::Build::new();
    bridge
        .cpp(true)
        .std("c++17")
        .file(manifest_dir.join("cpp/fsvr_c_api.cpp"))
        .include(manifest_dir.join("cpp"))
        .include(fsvr_dir.join("src"))
        .opt_level(3);
    if target_os == "windows" {
        bridge
            .flag_if_supported("/EHsc")
            .flag_if_supported("/utf-8");
    } else {
        bridge.flag("-ffp-contract=off");
    }
    bridge.compile("fsvr_c_api");

    // Locate static archives produced by CMake (both single-config and multi-config layouts).
    for dir in [
        build_dir.clone(),
        build_dir.join("Release"),
        build_dir.join("synp/cpp"),
        build_dir.join("synp/cpp/Release"),
    ] {
        if dir.exists() {
            println!("cargo:rustc-link-search=native={}", dir.display());
        }
    }

    println!("cargo:rustc-link-lib=static=fsvrLib");
    println!("cargo:rustc-link-lib=static=vop3host");
    println!("cargo:rustc-link-lib=static=synp");

    if target_os == "macos" {
        println!("cargo:rustc-link-lib=c++");
    } else if target_os == "linux" {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
