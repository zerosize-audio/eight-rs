// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Speed check in a test binary of its own, so that no other test runs at the same time.

use std::time::Instant;

use eight_core::{Fs1rState, FsvrDevice};

#[test]
fn polyphonic_realtime_benchmark() {
    let mut d = FsvrDevice::new();
    d.set_sample_rate(48_000.0);
    assert!(d.set_state(&Fs1rState::init_template(1))); // Formant pad + Filter + Hall2 + Symphonic
    for &n in &[48u8, 55, 60, 64, 67, 71] {
        d.send_note_on(0, n, 105);
    }
    let total_frames = 48_000usize * 2; // 2.0 seconds of 6-voice audio
    let block = 256usize;
    let mut l = vec![0.0f32; block];
    let mut r = vec![0.0f32; block];
    let start = Instant::now();
    for _ in 0..(total_frames / block) {
        d.process(&mut l, &mut r);
    }
    let elapsed = start.elapsed().as_secs_f64();
    let rt_x = 2.0 / elapsed.max(1e-9);
    eprintln!(
        "eight-core FSVR ({}) 6-voice polyphonic speed: {:.1}x RT",
        FsvrDevice::simd_name(),
        rt_x
    );
    // Shared CI machines are several times slower than a desktop, so this only catches a large slowdown.
    assert!(
        rt_x >= 4.0 || cfg!(debug_assertions),
        "expected >= 4x RT in release, got {rt_x:.1}x"
    );
}
