// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The list of an imported `.syx` file on the PROGRAMS page.

mod common;

use std::sync::Arc;

use common::Window;
use eight_core::Fs1rState;
use eight_core::sysex::bulk_dump;
use eight_plugin::editor::Page;
use eight_plugin::engine::Shared;

#[test]
fn a_click_loads_a_patch_of_the_imported_bank() {
    let bank: Vec<u8> = (0u8..3)
        .flat_map(|i| {
            let mut patch = Fs1rState::init_template(usize::from(i));
            patch.set_voice_name(0, &format!("BANKED{i}"));
            bulk_dump(0x51, 0, i, &patch.voices[0])
        })
        .collect();
    let mut window = Window::new(Arc::new(Shared::new()), Page::Programs);
    window.gui.editor.import_syx("bank.syx", &bank);

    // The bank's own list comes up, without a visit to another tab.
    let (row, place) = window.button("BANKED2");
    assert!(row.starts_with("VOICE003"), "{row}");
    window.click(place);
    assert_eq!(window.gui.editor.patch.voice_name(0), "BANKED2");

    window.gui.editor.prog_search = "banked1".to_owned();
    let (_, place) = window.button("BANKED1");
    window.click(place);
    assert_eq!(window.gui.editor.patch.voice_name(0), "BANKED1");
}

/// 128 performances and 128 voices, as an FS1R sends its internal memory.
fn full_bank() -> Vec<u8> {
    let mut patch = Fs1rState::init_template(0);
    let mut bank = Vec::new();
    for i in 0u8..128 {
        patch.set_perf_name(&format!("PERF{i:03}"));
        bank.extend(bulk_dump(0x11, 0, i, &patch.perf));
    }
    for i in 0u8..128 {
        patch.set_voice_name(0, &format!("VOICE{i:03}"));
        bank.extend(bulk_dump(0x51, 0, i, &patch.voices[0]));
    }
    bank
}

#[test]
fn every_patch_of_a_full_bank_loads_with_a_click() {
    let mut window = Window::new(Arc::new(Shared::new()), Page::Programs);
    window.gui.editor.import_syx("full.syx", &full_bank());
    let file = window.gui.editor.file.as_ref().unwrap();
    assert_eq!(file.patches.entries.len(), 256);
    // Backwards, because NAME shows the first one already.
    for i in (0..128).rev() {
        for (kind, voice) in [("PERF", false), ("VOICE", true)] {
            let name = format!("{kind}{i:03}");
            // In small letters, so that only the row has the name as it is.
            window.gui.editor.prog_search = name.to_lowercase();
            let (_, place) = window.button(&name);
            window.click(place);
            let patch = &window.gui.editor.patch;
            let loaded = if voice {
                patch.voice_name(0)
            } else {
                patch.perf_name()
            };
            assert_eq!(loaded, name);
        }
    }
}

#[test]
fn an_import_on_setup_goes_to_the_list_of_the_bank() {
    let bank = full_bank();
    let mut window = Window::new(Arc::new(Shared::new()), Page::Setup);
    window.gui.editor.import_syx("full.syx", &bank);
    assert_eq!(window.gui.editor.page, Page::Programs as usize);
    window.button("PERF001");

    // One patch has no list to pick from.
    let mut window = Window::new(Arc::new(Shared::new()), Page::Setup);
    let one = bulk_dump(0x51, 0, 0, &Fs1rState::init_template(0).voices[0]);
    window.gui.editor.import_syx("one.syx", &one);
    assert_eq!(window.gui.editor.page, Page::Setup as usize);
}
