// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

use std::env;
use std::path::PathBuf;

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
    println!(
        "cargo:rerun-if-changed={}",
        fsvr_dir.join("CMakeLists.txt").display()
    );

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
