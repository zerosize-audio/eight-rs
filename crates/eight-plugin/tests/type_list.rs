// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The list of types on the HOME page.

mod common;

use std::sync::Arc;

use common::Window;
use eight_plugin::editor::Page;
use eight_plugin::engine::Shared;
use eight_plugin::igfx::IgfxCategory;
use nih_plug_egui::egui::{Pos2, vec2};

/// The box beside TYPE.
fn open_list(window: &mut Window) -> Pos2 {
    let (_, place) = window.button("TYPE");
    window.click(place);
    window.frame(vec![]); // a new panel shows from its second frame
    place
}

#[test]
fn a_click_on_a_type_makes_a_sound_of_it() {
    let mut window = Window::new(Arc::new(Shared::new()), Page::Home);
    assert_eq!(window.gui.editor.igfx.category, IgfxCategory::Synth);
    for (_, types) in IgfxCategory::UI_GROUPS {
        for &category in types {
            let before = window.gui.editor.patch.clone();
            open_list(&mut window);
            // The list is on top, so it is painted after the box with the name of the chosen type.
            let place = window.place_of_last(category.label());
            window.click(place);
            assert_eq!(window.gui.editor.igfx.category, category);
            assert!(
                window.gui.editor.patch != before,
                "{category:?} made no sound"
            );
        }
    }
}

#[test]
fn a_click_beside_the_list_only_closes_it() {
    let mut window = Window::new(Arc::new(Shared::new()), Page::Home);
    let before = window.gui.editor.patch.clone();
    let place = open_list(&mut window);
    assert!(window.shows("DRUMS"));
    window.click(place + vec2(-400.0, 0.0));
    window.frame(vec![]);
    assert!(!window.shows("DRUMS"));
    assert_eq!(window.gui.editor.patch, before);
    assert_eq!(window.gui.editor.igfx.category, IgfxCategory::Synth);
}
