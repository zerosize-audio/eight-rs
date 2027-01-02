// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The editor while nothing on it moves.

mod common;

use std::sync::Arc;
use std::time::Duration;

use egui::ViewportId;
use eight_plugin::editor::Page;
use eight_plugin::engine::Shared;

use common::Window;

/// A note, a closed file dialog and the host ask for no frame, so the editor has to look by itself.
#[test]
fn an_editor_at_rest_still_looks_for_news() {
    let mut window = Window::new(Arc::new(Shared::new()), Page::Home);
    // Until the model behind the page stands still.
    let delay = (0..600)
        .map(|_| window.frame(vec![]).viewport_output[&ViewportId::ROOT].repaint_delay)
        .last()
        .unwrap();
    assert!(delay > Duration::from_millis(33), "it still moves");
    assert!(delay <= Duration::from_millis(100), "{delay:?}");
}
