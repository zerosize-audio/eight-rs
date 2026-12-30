// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Bring-Your-Own FS1R v1.20 EPROM, `.syx` patch/bank loader, and user settings persistence.
//!
//! No EPROM image or preset bank ships with `eight-rs`. Lookup tables from Yamaha's EPROM are
//! compiled in through FSVR; see `NOTICE.md`.
//! Users may optionally load their own 2 MB FS1R v1.20 EPROM image (`.bin` / `.rom` / `.zip`
//! auto-extracted into Application Support) or any `.syx` FS1R/DX7 bank at runtime.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

use eight_core::patch::EpromCatalog;
use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
use crate::mac_dialog;

pub const FS1R_EPROM_SIZE: usize = 2 * 1024 * 1024; // 2 MB v1.20 EPROM image

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserSettings {
    #[serde(default)]
    pub eprom_path: Option<PathBuf>,
    #[serde(default = "default_bg3d")]
    pub bg3d_enabled: bool,
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default = "default_polyphony")]
    pub polyphony: i32,
    #[serde(default = "default_true")]
    pub filter_poly32: bool,
    #[serde(default)]
    pub speed_tier: i32,
    #[serde(default = "default_true")]
    pub bend14: bool,
    #[serde(default = "default_true")]
    pub cutoff_glide: bool,
    /// Whether the output goes through the FS1R's converter and output filters.
    #[serde(default)]
    pub dac: bool,
}

fn default_bg3d() -> bool {
    true
}
fn default_ui_scale() -> f32 {
    0.625
}
fn default_polyphony() -> i32 {
    64
}
fn default_true() -> bool {
    true
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            eprom_path: None,
            bg3d_enabled: true,
            ui_scale: 0.625,
            polyphony: 64,
            filter_poly32: true,
            speed_tier: 0,
            bend14: true,
            cutoff_glide: true,
            dac: false,
        }
    }
}

#[must_use]
pub fn data_dir() -> PathBuf {
    let base = dirs::data_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("eight-rs")
}

#[must_use]
pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

#[must_use]
pub fn load_settings() -> UserSettings {
    let path = settings_path();
    fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_settings(settings: &UserSettings) {
    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = fs::write(settings_path(), json);
    }
}

/// Resolve an incoming EPROM file path; if `.zip`, extract the first 2 MB `.bin`/`.rom` entry
/// into `data_dir()/rom/` and return its extracted path.
pub fn resolve_eprom_path(input: &Path) -> Result<PathBuf, String> {
    if !input.exists() {
        return Err(format!("File not found: {}", input.display()));
    }
    let ext = input
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();

    if ext == "zip" {
        let file = fs::File::open(input).map_err(|e| format!("Failed to open zip: {e}"))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;
        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("Zip read error: {e}"))?;
            if entry.is_dir() {
                continue;
            }
            if entry.size() as usize == FS1R_EPROM_SIZE {
                // The size in the zip's header can lie, so stop reading just past the size we want.
                let mut bytes = Vec::with_capacity(FS1R_EPROM_SIZE + 1);
                entry
                    .by_ref()
                    .take(FS1R_EPROM_SIZE as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| format!("Zip extract error: {e}"))?;
                if !EpromCatalog::is_fs1r_image(&bytes) {
                    continue;
                }
                let rom_dir = data_dir().join("rom");
                fs::create_dir_all(&rom_dir).map_err(|e| format!("Cannot create rom dir: {e}"))?;
                let out_path = rom_dir.join("fs1r_eprom.bin");
                fs::write(&out_path, &bytes)
                    .map_err(|e| format!("Cannot write extracted EPROM: {e}"))?;
                return Ok(out_path);
            }
        }
        return Err("No 2 MB (2,097,152 byte) FS1R v1.20 EPROM found inside .zip archive".into());
    }

    let meta = fs::metadata(input).map_err(|e| format!("Cannot read metadata: {e}"))?;
    if meta.len() as usize != FS1R_EPROM_SIZE {
        return Err(format!(
            "Expected 2,097,152-byte FS1R v1.20 EPROM, got {} bytes",
            meta.len()
        ));
    }
    let bytes = fs::read(input).map_err(|e| format!("Cannot read file: {e}"))?;
    if !EpromCatalog::is_fs1r_image(&bytes) {
        return Err("This 2 MB file isn't an FS1R v1.20 EPROM".into());
    }
    Ok(input.to_path_buf())
}

/// A file the user picked, or why there was no dialog to pick it in.
pub type Picked = Result<PathBuf, String>;

/// Pick a file asynchronously without ever blocking or re-entering `baseview` on macOS.
pub fn pick_file_async(
    title: &'static str,
    exts: &'static [&'static str],
    tx: mpsc::Sender<Picked>,
) {
    let dialog = move || {
        rfd::FileDialog::new()
            .set_title(title)
            .add_filter(title, exts)
            .pick_file()
    };
    #[cfg(target_os = "macos")]
    mac_dialog::show(dialog, mac_dialog::OPEN, vec![title.to_owned()], tx);
    #[cfg(not(target_os = "macos"))]
    show_dialog(dialog, tx);
}

/// Save a file asynchronously without blocking the DAW UI thread.
pub fn save_file_async(
    title: &'static str,
    default_name: String,
    exts: &'static [&'static str],
    tx: mpsc::Sender<Picked>,
) {
    #[cfg(target_os = "macos")]
    let args = vec![title.to_owned(), default_name.clone()];
    let dialog = move || {
        rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(&default_name)
            .add_filter(title, exts)
            .save_file()
    };
    #[cfg(target_os = "macos")]
    mac_dialog::show(dialog, mac_dialog::SAVE, args, tx);
    #[cfg(not(target_os = "macos"))]
    show_dialog(dialog, tx);
}

#[cfg(not(target_os = "macos"))]
fn show_dialog(
    dialog: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    tx: mpsc::Sender<Picked>,
) {
    std::thread::spawn(move || {
        if let Some(path) = dialog() {
            let _ = tx.send(Ok(path));
        }
    });
}
