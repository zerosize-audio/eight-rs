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

/// Sync `ctx.zoom_factor()` to the current `EguiState` window size (call once per frame
/// before laying out the editor). Disables egui's keyboard zoom so scale always matches
/// the host window.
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
        CentralPanel, Event, Frame, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2, pos2,
    };
    use nih_plug_egui::{PointerHold, restated_pointer};

    #[test]
    fn default_size_fits_a_laptop() {
        assert_eq!(size_for(DEFAULT_SCALE), (800, 600));
        assert_eq!(size_for(MIN_SCALE), (640, 480));
        assert_eq!(size_for(1.0), (1280, 960));
        assert_eq!(size_for(MAX_SCALE), (2048, 1536));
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
        let _ = ctx.run(input(0.0), |c| apply_zoom(c, &state));
        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert!((ctx.zoom_factor() - 0.625).abs() < 1e-6);

        let state = EguiState::from_size(1280, 960);
        let _ = ctx.run(input(0.1), |c| apply_zoom(c, &state));
        assert!((ctx.zoom_factor() - 1.0).abs() < 1e-6);

        let state = EguiState::from_size(1600, 600);
        let _ = ctx.run(input(0.2), |c| apply_zoom(c, &state));
        assert!((ctx.zoom_factor() - fit((1600, 600))).abs() < 1e-6);
    }

    /// Simulates the resize grip in a host (AU/CLAP/VST3) that grants every requested size,
    /// fed the exact way vendored `egui-baseview`'s `EguiWindow` feeds egui.
    struct MockHostWindow {
        ctx: egui::Context,
        size: (u32, u32),
        pointer: Pos2,
        pointer_zoom: f32,
    }

    impl MockHostWindow {
        fn new() -> Self {
            Self {
                ctx: egui::Context::default(),
                size: size_for(DEFAULT_SCALE),
                pointer: Pos2::ZERO,
                pointer_zoom: 1.0,
            }
        }

        fn move_to(&mut self, native: Pos2) -> Event {
            self.pointer = native;
            self.pointer_zoom = self.ctx.zoom_factor();
            Event::PointerMoved(native / self.pointer_zoom)
        }

        fn frame(&mut self, mut events: Vec<Event>) {
            let zoom = self.ctx.zoom_factor();
            if let Some(pos) = restated_pointer(Some(self.pointer), self.pointer_zoom, zoom) {
                self.pointer_zoom = zoom;
                events.push(Event::PointerMoved(pos));
            }
            let window = Vec2::new(self.size.0 as f32, self.size.1 as f32);
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, window / zoom)),
                events,
                ..RawInput::default()
            };
            let viewport = input.viewports.entry(input.viewport_id).or_default();
            viewport.native_pixels_per_point = Some(1.0);
            self.ctx.begin_pass(input);
            let state = EguiState::from_size(self.size.0, self.size.1);
            apply_zoom(&self.ctx, &state);
            CentralPanel::default()
                .frame(Frame::NONE)
                .show(&self.ctx, |ui| {
                    let ev = window::resize_grip_within(
                        ui,
                        self.size,
                        DESIGN_SIZE,
                        DEFAULT_SCALE,
                        LIMITS,
                    );
                    self.size = ev.request.unwrap_or(self.size);
                });
            let _ = self.ctx.end_pass();
        }
    }

    #[test]
    fn a_grip_held_still_stays_at_the_size_it_was_dragged_to() {
        let mut window = MockHostWindow::new();
        window.frame(vec![]);
        let grip_pos = pos2(796.0, 596.0);
        let moved = window.move_to(grip_pos);
        window.frame(vec![moved]);
        let press = Event::PointerButton {
            pos: grip_pos / window.ctx.zoom_factor(),
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        };
        window.frame(vec![press]);

        // Drag outward past the window's old edge, then hold still with button down.
        let moved = window.move_to(pos2(960.0, 720.0));
        window.frame(vec![moved]);
        for _ in 0..20 {
            window.frame(vec![]);
            assert_eq!(window.size, (960, 720));
        }
    }

    #[test]
    fn a_drag_out_of_the_window_keeps_its_pointer_until_the_last_release() {
        let mut hold = PointerHold::default();
        assert!(hold.cursor_left(), "no button held: pointer is gone");

        hold.pressed();
        hold.pressed();
        assert!(!hold.cursor_left(), "drag continues outside the window");
        assert!(!hold.released(), "one button still held");
        assert!(
            hold.released(),
            "last button released outside: pointer gone"
        );
        assert!(!hold.released(), "stray release changes nothing");

        hold.pressed();
        assert!(!hold.cursor_left());
        hold.entered();
        assert!(!hold.released(), "back inside: pointer stays");
    }
}
