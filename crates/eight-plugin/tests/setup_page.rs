// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The DAC EMULATION button on the SETUP page.
//!
//! The page saves the settings of whoever runs it, so the test gives itself a home of its own. That
//! needs a process with a single test in it, and it can't be done on Windows.
#![cfg(unix)]

mod common;

use std::sync::Arc;

use eight_plugin::editor::Page;
use eight_plugin::engine::{EngineCmd, Shared};
use eight_plugin::os_files;

use common::Window;

#[test]
fn the_dac_button_switches_the_engine_and_is_remembered() {
    let home = std::env::temp_dir().join(format!("eight-rs-setup-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    // SAFETY: This process runs this one test, and nothing else reads the environment meanwhile.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_DATA_HOME", &home);
    }
    assert!(os_files::data_dir().starts_with(&home));

    let shared = Arc::new(Shared::new());
    let mut window = Window::new(Arc::clone(&shared), Page::Setup);

    let (text, place) = window.button("DACEMULATION");
    assert_eq!(text, "OFF");
    for on in [true, false, true] {
        window.click(place);
        assert_eq!(
            window.button("DACEMULATION").0,
            if on { "ON" } else { "OFF" }
        );
        assert_eq!(os_files::load_settings().dac, on);
        let sent = std::mem::take(&mut *shared.cmds.lock().unwrap());
        assert!(matches!(sent[..], [EngineCmd::SetDac(sent)] if sent == on));
    }
    std::fs::remove_dir_all(&home).unwrap();
}
