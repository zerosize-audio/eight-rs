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
