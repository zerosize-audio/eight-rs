// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! How long **RANDOM** takes to make a sound. This test has a file of its own because the tests of one
//! file run at the same time, and the ones that render audio would slow it down.

#[test]
fn a_sound_takes_less_than_two_milliseconds() {
    eight_plugin::igfx::checks::is_fast(&eight_plugin::igfx::load_model());
}
