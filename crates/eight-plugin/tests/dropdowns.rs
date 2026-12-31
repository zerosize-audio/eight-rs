// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The lists of LFO waves, spectral forms, effect types and controller destinations.

mod common;

use std::sync::Arc;

use common::Window;
use eight_core::sysex::{
    CTRL_DESTS, INSERTION_TYPES, LFO_WAVES, REVERB_TYPES, SPECTRAL_FORMS, VARIATION_TYPES,
};
use eight_plugin::editor::Page;
use eight_plugin::engine::Shared;
use nih_plug_egui::egui::{
    Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase, pos2,
    vec2,
};

type Value = fn(&eight_core::Fs1rState) -> u8;

/// Every list: its page, its caption, its names, and the number that the patch holds for it.
const LISTS: [(Page, &str, &[&str], Value); 7] = [
    (Page::Ops, "SPECTRAL FORM", &SPECTRAL_FORMS, |p| {
        p.op_bits(0, 0, 4, 0, 3)
    }),
    (Page::Filter, "LFO 1 WAVE", &LFO_WAVES, |p| p.voice(0, 0x10)),
    (Page::Filter, "LFO 2 WAVE", &LFO_WAVES, |p| p.voice(0, 0x18)),
    (Page::Fx, "REVERB TYPE", &REVERB_TYPES, |p| p.perf_fx(0x58)),
    (Page::Fx, "VARIATION TYPE", &VARIATION_TYPES, |p| {
        p.perf_fx(0x5B)
    }),
    (Page::Fx, "INSERTION TYPE", &INSERTION_TYPES, |p| {
        p.perf_fx(0x5F)
    }),
    (Page::Parts, "DESTINATION", &CTRL_DESTS, |p| {
        p.perf_c(0x40) & 0x3F
    }),
];

/// Click the box under the caption.
fn click_box(window: &mut Window, caption: &str) -> Pos2 {
    let mut place = window.place_of_last(caption);
    place.y += 25.0;
    window.click(place);
    window.frame(vec![]); // a new panel shows from its second frame
    place
}

#[test]
fn a_click_on_a_name_chooses_it() {
    for (page, caption, names, value) in LISTS {
        let mut window = Window::new(Arc::new(Shared::new()), page);
        // From the last to the first, so that every click changes something.
        for (i, name) in names.iter().enumerate().rev() {
            click_box(&mut window, caption);
            let place = window.place_in_list(names, i).expect("the list is open");
            window.click(place);
            let now = usize::from(value(&window.gui.editor.patch));
            assert_eq!(now, i, "{caption}: {name}");
            window.frame(vec![]);
        }
    }
}

#[test]
fn a_click_elsewhere_only_closes_the_list() {
    for (page, caption, names, value) in LISTS {
        let mut window = Window::new(Arc::new(Shared::new()), page);
        let before = value(&window.gui.editor.patch);
        let shown = |window: &mut Window| window.place_in_list(names, 0).is_some();
        let place = click_box(&mut window, caption);
        assert!(shown(&mut window), "{caption} did not open");
        window.click(place);
        window.frame(vec![]);
        assert!(!shown(&mut window), "{caption} did not close");
        click_box(&mut window, caption);
        window.click(pos2(4.0, 4.0));
        window.frame(vec![]);
        assert!(!shown(&mut window), "{caption} did not close");
        assert_eq!(value(&window.gui.editor.patch), before, "{caption}");
    }
}

#[test]
fn a_list_is_closed_after_another_page() {
    let mut window = Window::new(Arc::new(Shared::new()), Page::Fx);
    click_box(&mut window, "REVERB TYPE");
    assert!(window.shows("BASEMENT"));
    let tab = window.place_of_last("PROGRAMS");
    window.click(tab);
    window.gui.set_page(Page::Fx);
    window.frame(vec![]);
    window.frame(vec![]);
    assert!(!window.shows("BASEMENT"));
}

#[test]
fn the_wheel_typing_and_a_right_click_change_it_too() {
    let mut window = Window::new(Arc::new(Shared::new()), Page::Filter);
    let wave = |window: &Window| usize::from(window.gui.editor.patch.voice(0, 0x10));
    let stored = wave(&window);
    let mut place = window.place_of_last("LFO 1 WAVE");
    place.y += 25.0;

    window.frame(vec![Event::PointerMoved(place)]);
    let notch = if stored == 0 { 1.0 } else { -1.0 };
    window.frame(vec![Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0.0, notch),
        modifiers: Modifiers::NONE,
        phase: TouchPhase::Move,
        source: MouseWheelSource::Unknown,
    }]);
    assert_eq!(wave(&window), stored.wrapping_add_signed(notch as isize));

    window.click(place);
    window.click(place); // a double-click
    window.frame(vec![]);
    assert!(window.place_in_list(&LFO_WAVES, 0).is_none());
    let key = |key, command| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: if command {
            Modifiers::COMMAND
        } else {
            Modifiers::NONE
        },
    };
    window.frame(vec![key(Key::A, true), Event::Text("square".into())]);
    window.frame(vec![key(Key::Enter, false)]);
    window.frame(vec![]);
    assert_eq!(LFO_WAVES[wave(&window)], "SQUARE");

    for pressed in [true, false] {
        window.frame(vec![Event::PointerButton {
            pos: place,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        }]);
    }
    assert_eq!(wave(&window), stored);
    window.frame(vec![]);
    assert!(window.place_in_list(&LFO_WAVES, 0).is_none());
}
