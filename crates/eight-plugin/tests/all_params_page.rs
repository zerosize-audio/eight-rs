// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The ALL PARAMS page: a search finds a parameter of any page, and an edit goes to the patch and
//! to the engine.

mod common;

use std::sync::Arc;

use eight_core::fs1r_params::{Param, Target};
use eight_plugin::editor::Page;
use eight_plugin::engine::{EngineCmd, Shared};
use nih_plug_egui::egui::{Event, Modifiers, PointerButton, Pos2};

use common::Window;

fn press(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn drag(window: &mut Window, from: Pos2, by: f32) {
    window.frame(vec![Event::PointerMoved(from)]);
    window.frame(vec![press(from, true)]);
    for step in 1..=10 {
        let x = from.x + by * step as f32 / 10.0;
        window.frame(vec![Event::PointerMoved(Pos2::new(x, from.y))]);
    }
    window.frame(vec![press(Pos2::new(from.x + by, from.y), false)]);
}

#[test]
fn a_found_parameter_can_be_edited() {
    let shared = Arc::new(Shared::new());
    let mut window = Window::new(Arc::clone(&shared), Page::AllParams);
    // One parameter of each kind of memory, none of which has a knob on another page
    for (search, label, id) in [
        ("master tune", "MASTERTUNE", "sys.tune"),
        ("speed velocity", "FSEQSPEEDVELOCITY", "fseq.speed_vel"),
        ("part velocity depth", "VELOCITYDEPTH", "part.vel_depth"),
        ("fm ctrl 3 depth", "FMCTRL3DEPTH", "voice.fm_ctrl.3.depth"),
        ("unvoiced eg level 2", "EGLEVEL2", "op.u.eg_l2"),
    ] {
        let param = Param::by_id(id).unwrap();
        let at = Target { part: 2, op: 0 };
        window.gui.editor.active_part = at.part;
        window.gui.editor.all_params.search = search.to_owned();
        window.frame(vec![]);
        shared.cmds.lock().unwrap().clear();

        let before = window.gui.editor.patch.param(param, at);
        let (_, place) = window.button(label);
        drag(
            &mut window,
            place,
            if before == param.max { -60.0 } else { 60.0 },
        );

        let after = window.gui.editor.patch.param(param, at);
        assert_ne!(before, after, "{id}");
        let expected = window.gui.editor.patch.clone().set_param(param, at, after);
        let sent = std::mem::take(&mut *shared.cmds.lock().unwrap());
        let last = sent.iter().rev().find_map(|cmd| match cmd {
            EngineCmd::Midi(message) => Some(message.as_slice().to_vec()),
            _ => None,
        });
        assert_eq!(last.as_deref(), Some(&expected[..]), "{id}");
    }
}
