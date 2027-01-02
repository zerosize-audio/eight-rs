// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The editor in a window that isn't shown, to click in and read from.

use std::sync::Arc;

use eight_plugin::editor::Page;
use eight_plugin::editor::snapshot::SnapshotGui;
use eight_plugin::engine::Shared;
use eight_plugin::params::{EDITOR_SIZE, EightParams, fs1r_skin};
use nih_plug_egui::egui::{
    Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
};

pub struct Window {
    ctx: Context,
    pub gui: SnapshotGui,
}

impl Window {
    pub fn new(shared: Arc<Shared>, page: Page) -> Self {
        let ctx = Context::default();
        zerosize_ui::install(&ctx, fs1r_skin());
        let mut gui = SnapshotGui::new(shared, Arc::new(EightParams::default()));
        gui.set_page(page);
        let mut window = Self { ctx, gui };
        window.frame(vec![]);
        window
    }

    pub fn frame(&mut self, events: Vec<Event>) -> FullOutput {
        let size = vec2(EDITOR_SIZE.0 as f32, EDITOR_SIZE.1 as f32);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..RawInput::default()
        };
        let mut output = self.ctx.run_ui(input, |ui| self.gui.show(ui));
        // Nothing is drawn here, and egui wants the textures taken.
        output.textures_delta.clear();
        output
    }

    #[allow(dead_code, reason = "not every test clicks")]
    pub fn click(&mut self, pos: Pos2) {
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

    #[allow(dead_code, reason = "not every test looks for a text")]
    pub fn shows(&mut self, text: &str) -> bool {
        self.places(text).next().is_some()
    }

    /// Where the text stands that is painted last, so on top of the others.
    #[allow(dead_code, reason = "not every test looks for a text")]
    pub fn place_of_last(&mut self, text: &str) -> Pos2 {
        self.places(text)
            .last()
            .unwrap_or_else(|| panic!("no {text} on the page"))
    }

    /// Where a name of an open list stands, or `None` while the list is closed. The list is on top, so
    /// its names are painted last, one after the other.
    #[allow(dead_code, reason = "not every test opens a list")]
    pub fn place_in_list(&mut self, names: &[&str], i: usize) -> Option<Pos2> {
        let glyphs = glyphs(&self.frame(vec![]));
        let letters = |names: &[&str]| names.concat().replace(' ', "");
        let (all, before) = (letters(names), letters(&names[..i]).chars().count());
        let n = all.chars().count();
        let read = |row: &[(String, Rect)]| row.iter().map(|(c, _)| c.as_str()).collect::<String>();
        let start = glyphs.windows(n).rposition(|row| read(row) == all)?;
        Some(glyphs[start + before].1.center())
    }

    fn places(&mut self, text: &str) -> impl Iterator<Item = Pos2> {
        let glyphs = glyphs(&self.frame(vec![]));
        let text = text.replace(' ', ""); // spaces aren't painted
        let n = text.len();
        let found: Vec<_> = glyphs
            .windows(n)
            .filter(|row| {
                row.iter()
                    .map(|(c, _)| c.as_str())
                    .eq(text.split("").filter(|c| !c.is_empty()))
            })
            .map(|row| row[0].1.center())
            .collect();
        found.into_iter()
    }

    #[allow(dead_code, reason = "not every test looks for a button")]
    /// What stands in the row after this name, and where it starts.
    pub fn button(&mut self, name: &str) -> (String, Pos2) {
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

/// The page's letters with their places, whether a text is painted whole or letter by letter.
fn glyphs(output: &FullOutput) -> Vec<(String, Rect)> {
    fn collect(shape: &Shape, out: &mut Vec<(String, Rect)>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            Shape::Text(text) => {
                for row in &text.galley.rows {
                    let origin = text.pos + row.pos.to_vec2();
                    for glyph in row.glyphs.iter().filter(|g| !g.chr.is_whitespace()) {
                        let rect = glyph.logical_rect().translate(origin.to_vec2());
                        out.push((glyph.chr.to_string(), rect));
                    }
                }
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
