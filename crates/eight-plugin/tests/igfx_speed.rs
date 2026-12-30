// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! How long **RANDOM** takes to make a sound. This test has a file of its own because the tests of one
//! file run at the same time, and the ones that render audio would slow it down.

use std::time::Instant;

use eight_plugin::igfx::{IgfxCategory, IgfxModel, IgfxRng};

#[test]
fn a_sound_takes_less_than_two_milliseconds() {
    let model = IgfxModel::load_embedded();
    let mut scratch = model.make_scratch();
    let mut rng = IgfxRng::new(77);

    // The fastest of several rounds: the others can only be slower because of something else.
    let fastest = (0..10)
        .map(|_| {
            let start = Instant::now();
            for category in IgfxCategory::ALL {
                let _ = model.generate_with_scratch(category, 1.0, &mut rng, &mut scratch);
            }
            start.elapsed().as_secs_f64() * 1000.0 / IgfxCategory::ALL.len() as f64
        })
        .fold(f64::INFINITY, f64::min);
    eprintln!("{fastest:.3} ms per sound");
    if cfg!(not(debug_assertions)) {
        assert!(
            fastest < 2.0,
            "{fastest:.3} ms per sound, the limit is 2 ms"
        );
    }
}
