// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Editor window scaling and aspect-locked resize grip (matching `zerosize-audio/bluebox`
//! and `k5000rs` AU/CLAP/VST3 resize-drag fixes).
//!
//! The UI is laid out on a fixed `1280 × 960` logical design grid and zoomed as a whole to
//! fill the host window between `MIN_SCALE` (`0.5` = `640 × 480`) and `MAX_SCALE` (`1.6` =
//! `2048 × 1536`). Dragging the bottom-right grip asks the host for a new size via
//! `EguiState::set_requested_size`; double-clicking resets to `DEFAULT_SCALE` (`800 × 600`).

use nih_plug_egui::EguiState;
use nih_plug_egui::egui::{self, Ui};
use zerosize_ui::metrics;
use zerosize_ui::window::{self, ScaleLimits};

pub const DESIGN_SIZE: (u32, u32) = (metrics::CANVAS_W as u32, metrics::CANVAS_H as u32);
pub const MIN_SCALE: f32 = 0.5;
pub const MAX_SCALE: f32 = 1.6;
pub const DEFAULT_SCALE: f32 = 0.625; // 800 × 600 default host window

const LIMITS: ScaleLimits = ScaleLimits {
    min: MIN_SCALE,
    max: MAX_SCALE,
};

#[must_use]
pub fn size_for(scale: f32) -> (u32, u32) {
    LIMITS.scaled_size(DESIGN_SIZE, scale)
}

#[must_use]
pub fn fit(window: (u32, u32)) -> f32 {
    window::fit_scale(window, DESIGN_SIZE)
}

/// Whether a `window` is at `scale`: the host applied the size asked for, and didn't refuse it.
#[must_use]
pub fn applied(scale: f32, window: (u32, u32)) -> bool {
    window == size_for(scale)
}

/// Sync `ctx.zoom_factor()` to the current `EguiState` window size. Call first in every pass: the
/// kit then lays a frame out again for a window that changed size. Disables egui's keyboard zoom
/// so the scale always matches the host window.
pub fn apply_zoom(ctx: &egui::Context, state: &EguiState) {
    window::apply_zoom_within(ctx, state.size(), DESIGN_SIZE, LIMITS);
}

/// Draw the bottom-right aspect-locked resize grip via `zerosize_ui::window::resize_grip_within`,
/// request the new window size from the host through `EguiState::set_requested_size`, and
/// return `Some(scale)` when the user settles on a new scale (end of drag or double-click).
pub fn grip(ui: &mut Ui, state: &EguiState) -> Option<f32> {
    let ev = window::resize_grip_within(ui, state.size(), DESIGN_SIZE, DEFAULT_SCALE, LIMITS);
    if let Some(size) = ev.request {
        state.set_requested_size(size);
    }
    ev.settled
}

#[cfg(test)]
mod tests {
    use super::*;
    use nih_plug_egui::egui::{
        CentralPanel, Event, Frame, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2,
        ViewportCommand, ViewportId, pos2,
    };

    #[test]
    fn default_size_fits_a_laptop() {
        assert_eq!(size_for(DEFAULT_SCALE), (800, 600));
        assert_eq!(size_for(MIN_SCALE), (640, 480));
        assert_eq!(size_for(1.0), (1280, 960));
        assert_eq!(size_for(MAX_SCALE), (2048, 1536));
    }

    #[test]
    fn a_scale_is_applied_only_at_its_size() {
        assert!(applied(1.0, (1280, 960)));
        assert!(!applied(1.0, (800, 600)), "the host refused");
    }

    #[test]
    fn the_zoom_follows_the_window_the_host_gave() {
        let ctx = egui::Context::default();
        let input = |t: f64| RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 960.0))),
            time: Some(t),
            ..RawInput::default()
        };
        let state = EguiState::from_size(800, 600);
        ctx.run_ui(input(0.0), |ui| apply_zoom(ui.ctx(), &state))
            .drop_without_applying_deltas();
        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert!((ctx.zoom_factor() - 0.625).abs() < 1e-6);

        let state = EguiState::from_size(1280, 960);
        ctx.run_ui(input(0.1), |ui| apply_zoom(ui.ctx(), &state))
            .drop_without_applying_deltas();
        assert!((ctx.zoom_factor() - 1.0).abs() < 1e-6);

        let state = EguiState::from_size(1600, 600);
        ctx.run_ui(input(0.2), |ui| apply_zoom(ui.ctx(), &state))
            .drop_without_applying_deltas();
        assert!((ctx.zoom_factor() - fit((1600, 600))).abs() < 1e-6);
    }

    /// A window in a host (AU/CLAP/VST3) that grants every requested size, fed the way vendored
    /// `egui-baseview`'s `EguiWindow` feeds egui: one screen per frame, the pointer unzoomed.
    struct MockHostWindow {
        ctx: egui::Context,
        size: (u32, u32),
        native_ppp: f32,
        pointer: Pos2,
    }

    /// What the last pass of a frame was laid out as.
    struct Laid {
        points: Vec2,
        pixels: Vec2,
        inner_size: Option<Vec2>,
    }

    impl MockHostWindow {
        fn new(native_ppp: f32) -> Self {
            Self {
                ctx: egui::Context::default(),
                size: size_for(DEFAULT_SCALE),
                native_ppp,
                pointer: Pos2::ZERO,
            }
        }

        fn move_to(&mut self, native: Pos2) -> Event {
            self.pointer = native;
            Event::PointerMoved(native / self.ctx.zoom_factor())
        }

        fn button(&self, pressed: bool) -> Event {
            Event::PointerButton {
                pos: self.pointer / self.ctx.zoom_factor(),
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }
        }

        /// One frame. `resize` is a size the host grants as the update starts, which is when
        /// `nih_plug_egui` resizes the window; the grip is drawn and takes what it asks for.
        fn frame(&mut self, events: Vec<Event>, mut resize: Option<(u32, u32)>) -> Laid {
            let window = Vec2::new(self.size.0 as f32, self.size.1 as f32);
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(
                    Pos2::ZERO,
                    window / self.ctx.zoom_factor(),
                )),
                events,
                ..RawInput::default()
            };
            let viewport = input.viewports.entry(input.viewport_id).or_default();
            viewport.native_pixels_per_point = Some(self.native_ppp);
            let mut points = Vec2::ZERO;
            let mut output = self.ctx.run_ui(input, |ui| {
                if let Some(size) = resize.take() {
                    self.size = size;
                }
                let state = EguiState::from_size(self.size.0, self.size.1);
                apply_zoom(ui.ctx(), &state);
                points = ui.ctx().viewport_rect().size();
                CentralPanel::default().frame(Frame::NONE).show(ui, |ui| {
                    let ev = window::resize_grip_within(
                        ui,
                        self.size,
                        DESIGN_SIZE,
                        DEFAULT_SCALE,
                        LIMITS,
                    );
                    self.size = ev.request.unwrap_or(self.size);
                });
            });
            let inner_size = output.viewport_output[&ViewportId::ROOT]
                .commands
                .iter()
                .rev()
                .find_map(|c| match c {
                    ViewportCommand::InnerSize(size) => Some(*size * self.ctx.zoom_factor()),
                    _ => None,
                });
            let pixels = points * output.pixels_per_point;
            output.textures_delta.clear();
            Laid {
                points,
                pixels,
                inner_size,
            }
        }
    }

    #[test]
    fn a_resize_inside_a_frame_is_laid_out_for_the_new_window() {
        for ppp in [1.0, 2.0] {
            let mut window = MockHostWindow::new(ppp);
            window.frame(vec![], None);
            for size in [
                (1000, 750),
                (1280, 960),
                (1600, 1200),
                (880, 660),
                (640, 480),
                (800, 600),
            ] {
                let laid = window.frame(vec![], Some(size));
                let design = Vec2::new(DESIGN_SIZE.0 as f32, DESIGN_SIZE.1 as f32);
                let asked = Vec2::new(size.0 as f32, size.1 as f32);
                assert!(
                    (laid.points - design).length() < 0.01,
                    "{size:?} at {ppp}x: laid out at {} points",
                    laid.points
                );
                assert!(
                    (laid.pixels - asked * ppp).length() < 0.01,
                    "{size:?} at {ppp}x: laid out at {} pixels",
                    laid.pixels
                );
                let inner = laid.inner_size.expect("the window is asked for its size");
                assert!((inner - asked).length() < 0.01, "{size:?}: asked {inner}");
            }
        }
    }

    #[test]
    fn a_grip_held_still_stays_at_the_size_it_was_dragged_to() {
        let mut window = MockHostWindow::new(1.0);
        window.frame(vec![], None);
        let moved = window.move_to(pos2(796.0, 596.0));
        window.frame(vec![moved], None);
        let press = window.button(true);
        window.frame(vec![press], None);

        // Drag outward past the window's old edge, then hold still with button down. The corner
        // keeps the 4 px it was grabbed from, so the window is that much past the pointer.
        let moved = window.move_to(pos2(960.0, 720.0));
        window.frame(vec![moved], None);
        for _ in 0..20 {
            window.frame(vec![], None);
            assert_eq!(window.size, (965, 724));
        }
    }

    #[test]
    fn a_drag_goes_on_outside_the_window_until_the_button_is_released() {
        let mut window = MockHostWindow::new(1.0);
        window.frame(vec![], None);
        let moved = window.move_to(pos2(796.0, 596.0));
        window.frame(vec![moved], None);
        let press = window.button(true);
        window.frame(vec![press], None);

        // The system reports the pointer gone as it leaves, button still held.
        let moved = window.move_to(pos2(960.0, 720.0));
        window.frame(vec![moved, Event::PointerGone], None);
        let moved = window.move_to(pos2(1120.0, 840.0));
        window.frame(vec![moved], None);
        window.frame(vec![], None);
        assert_eq!(window.size, (1125, 844));

        window.pointer = pos2(1300.0, 975.0);
        let release = window.button(false);
        window.frame(vec![release], None);
        let size = window.size;
        let moved = window.move_to(pos2(700.0, 525.0));
        window.frame(vec![moved], None);
        window.frame(vec![], None);
        assert_eq!(window.size, size, "the release outside ended the drag");
    }
}
