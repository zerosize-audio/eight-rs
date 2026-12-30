// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! File dialogs on macOS that can't take the host down.
//!
//! macOS draws the file panel in a process of its own. When that process doesn't answer, `openPanel`
//! blocks for about a minute and returns nil. That was seen on a slow cloud machine with an Intel CPU
//! and macOS 26, in a program without any plugin too. rfd panics on the nil, and a panic on the host's main queue ends the host.
//! So this asks for a panel first, and if there is none, has `osascript` show the dialog, which waits
//! for the panel for as long as it takes, and in a process of its own.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

use crate::os_files::Picked;

/// Set once macOS had no panel, so that the next dialog doesn't wait a minute for it again.
static NO_PANEL: AtomicBool = AtomicBool::new(false);

pub const OPEN: &str = "POSIX path of (choose file with prompt (item 1 of argv))";
pub const SAVE: &str =
    "POSIX path of (choose file name with prompt (item 1 of argv) default name (item 2 of argv))";

/// Show `native`, or without a panel the dialog of the AppleScript expression `script`, which gets
/// `args`. A cancelled dialog sends nothing.
pub fn show(
    native: impl FnOnce() -> Option<PathBuf> + Send + 'static,
    script: &'static str,
    args: Vec<String>,
    tx: mpsc::Sender<Picked>,
) {
    dispatch2::DispatchQueue::main().exec_async(move || {
        if !NO_PANEL.load(Ordering::Relaxed) && has_panel() {
            // The panel can still be missing when rfd asks for one itself.
            if let Ok(path) = catch_unwind(AssertUnwindSafe(native)) {
                if let Some(path) = path {
                    let _ = tx.send(Ok(path));
                }
                return;
            }
        }
        NO_PANEL.store(true, Ordering::Relaxed);
        if script == OPEN {
            let _ = tx.send(Err(
                "macOS IS SLOW TO SHOW ITS FILE DIALOG. YOU CAN DROP THE FILE HERE".to_owned(),
            ));
        }
        std::thread::spawn(move || {
            if let Some(picked) = ask_osascript(script, &args) {
                let _ = tx.send(picked);
            }
        });
    });
}

/// Whether macOS gives this process a file panel. Main thread only.
fn has_panel() -> bool {
    // SAFETY: `+[NSOpenPanel openPanel]` takes nothing and returns an object or nil. It runs on the
    // main queue, which is the main thread.
    let panel: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSOpenPanel), openPanel] };
    panel.is_some()
}

fn ask_osascript(script: &str, args: &[String]) -> Option<Picked> {
    let output = Command::new("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "activate",
            "-e",
            script,
            "-e",
            "end run",
        ])
        .args(args)
        .output();
    let failed = |why: String| Some(Err(format!("macOS SHOWS NO FILE DIALOG: {why}")));
    match output {
        Ok(out) if out.status.success() => {
            let path = String::from_utf8_lossy(&out.stdout);
            Some(Ok(PathBuf::from(path.trim_end_matches('\n'))))
        }
        Ok(out) => {
            let why = String::from_utf8_lossy(&out.stderr);
            // -128: the user cancelled.
            if why.contains("(-128)") {
                None
            } else {
                failed(why.trim().to_owned())
            }
        }
        Err(e) => failed(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_from_osascript_opens_the_picked_file() {
        // macOS may spell the ü differently in the path it gives back, but it is the same file.
        let name = format!("eight-rs {} ü \"v1.20\".bin", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, b"picked").unwrap();
        let script = "POSIX path of (POSIX file (item 1 of argv))";
        let picked = ask_osascript(script, &[path.to_str().unwrap().to_owned()]);
        let read = std::fs::read(picked.unwrap().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read.unwrap(), b"picked");
    }

    #[test]
    fn a_cancelled_dialog_picks_nothing_and_an_error_is_told() {
        assert_eq!(ask_osascript("error number -128", &[]), None);
        let told = ask_osascript("error \"no screen\"", &[]);
        assert!(matches!(told, Some(Err(why)) if why.contains("no screen")));
    }
}
