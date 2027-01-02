// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The editor in a window that isn't shown, to click in and read from.

use std::sync::Arc;

use egui::{
    Context, Event, FullOutput, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, vec2,
};
use eight_plugin::editor::Page;
use eight_plugin::editor::snapshot::SnapshotGui;
use eight_plugin::engine::Shared;
use eight_plugin::params::{EDITOR_SIZE, EightParams, fs1r_skin};

pub struct Window {
    ctx: Context,
    pub gui: SnapshotGui,
}

/// A knob on the page: its name without spaces, and its ring.
#[allow(dead_code, reason = "not every test turns knobs")]
pub struct Knob {
    pub label: String,
    pub center: Pos2,
    radius: f32,
}

impl Knob {
    /// What stands in the ring.
    fn value(&self, output: &FullOutput) -> String {
        let inside = Rect::from_center_size(self.center, vec2(1.8, 0.8) * self.radius);
        read_in(&glyphs(output), inside)
    }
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

    /// Clicks, and says which link that opens.
    #[allow(dead_code, reason = "not every test opens links")]
    pub fn click_for_url(&mut self, pos: Pos2) -> Option<String> {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![button(true)]);
        let output = self.frame(vec![button(false)]);
        output
            .platform_output
            .commands
            .into_iter()
            .find_map(|command| match command {
                egui::OutputCommand::OpenUrl(open) => Some(open.url),
                _ => None,
            })
    }

    /// Drags the knob, down for a positive `by`, and says what it shows at the end. A knob of the
    /// host's shows that only while it is held: there is no host here to keep it.
    #[allow(dead_code, reason = "not every test turns knobs")]
    pub fn turn(&mut self, knob: &Knob, by: f32) -> String {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let from = knob.center;
        let to = from + vec2(0.0, by);
        self.frame(vec![Event::PointerMoved(from)]);
        self.frame(vec![button(from, true)]);
        self.frame(vec![Event::PointerMoved(from.lerp(to, 0.5))]);
        let output = self.frame(vec![Event::PointerMoved(to)]);
        self.frame(vec![button(to, false)]);
        knob.value(&output)
    }

    /// The knobs that show their value inside their ring.
    #[allow(dead_code, reason = "not every test turns knobs")]
    pub fn knobs(&mut self) -> Vec<Knob> {
        let output = self.frame(vec![]);
        let glyphs = glyphs(&output);
        let mut knobs: Vec<Knob> = Vec::new();
        for (center, radius) in rings(&output) {
            if knobs.iter().any(|knob| knob.center == center) {
                continue;
            }
            // The name is the line right below the ring.
            let below = Rect::from_min_max(
                center + vec2(-52.0, radius),
                center + vec2(52.0, radius + 26.0),
            );
            let knob = Knob {
                label: read_in(&glyphs, below),
                center,
                radius,
            };
            if !knob.value(&output).is_empty() {
                knobs.push(knob);
            }
        }
        knobs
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

    /// Where the text stands that is painted first.
    #[allow(dead_code, reason = "not every test looks for a text")]
    pub fn place_of_first(&mut self, text: &str) -> Pos2 {
        self.places(text)
            .next()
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

fn read_in(glyphs: &[(String, Rect)], area: Rect) -> String {
    let inside = |(_, rect): &&(String, Rect)| area.contains(rect.center());
    glyphs
        .iter()
        .filter(inside)
        .map(|(c, _)| c.as_str())
        .collect()
}

/// The circles as large as a knob.
fn rings(output: &FullOutput) -> Vec<(Pos2, f32)> {
    fn collect(shape: &Shape, out: &mut Vec<(Pos2, f32)>) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, out)),
            Shape::Circle(circle) if circle.radius > 20.0 => {
                out.push((circle.center, circle.radius));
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
