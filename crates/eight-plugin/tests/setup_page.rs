// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The DAC EMULATION button on the SETUP page.
//!
//! The page saves the settings of whoever runs it, so the test gives itself a home of its own. That
//! needs a process with a single test in it, and it can't be done on Windows.
#![cfg(unix)]

use std::sync::Arc;

use eight_plugin::editor::Page;
use eight_plugin::editor::snapshot::SnapshotGui;
use eight_plugin::engine::{EngineCmd, Shared};
use eight_plugin::os_files;
use eight_plugin::params::{EDITOR_SIZE, EightParams, fs1r_skin};
use nih_plug_egui::egui::{
    Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
};

struct Window {
    ctx: Context,
    gui: SnapshotGui,
}

impl Window {
    fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let size = vec2(EDITOR_SIZE.0 as f32, EDITOR_SIZE.1 as f32);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..RawInput::default()
        };
        self.ctx.run(input, |ctx| self.gui.show(ctx))
    }

    fn click(&mut self, pos: Pos2) {
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// What the button in the row with this name says, and where it is.
    fn button(&mut self, name: &str) -> (String, Pos2) {
        let glyphs = glyphs(&self.frame(vec![]));
        let read = |row: &[(String, Rect)]| row.iter().map(|(c, _)| c.as_str()).collect::<String>();
        let start = (0..glyphs.len())
            .find(|&i| read(&glyphs[i..]).starts_with(name))
            .unwrap_or_else(|| panic!("no {name} on the page"));
        let end = glyphs[start].1.center().y + 20.0;
        let row: Vec<_> = glyphs[start + name.len()..]
            .iter()
            .take_while(|(_, rect)| rect.center().y < end)
            .cloned()
            .collect();
        (read(&row), row[0].1.center())
    }
}

/// The page's letters with their places. The widgets paint most texts letter by letter.
fn glyphs(output: &FullOutput) -> Vec<(String, Rect)> {
    fn collect(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            Shape::Text(text) if !text.galley.text().trim().is_empty() => {
                out.push((text.galley.text().to_owned(), text.visual_bounding_rect()));
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for clipped in &output.shapes {
        collect(&clipped.shape, &mut out);
    }
    out
}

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
    let ctx = Context::default();
    zerosize_ui::install(&ctx, fs1r_skin());
    let mut gui = SnapshotGui::new(Arc::clone(&shared), Arc::new(EightParams::default()));
    gui.set_page(Page::Setup);
    let mut window = Window { ctx, gui };
    window.frame(vec![]);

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
