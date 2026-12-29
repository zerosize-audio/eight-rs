// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The Init patches have to play the key you press, at a level you can hear.

use std::f64::consts::TAU;

use eight_core::{Fs1rState, FsvrDevice};

const RATE: f64 = 48_000.0;

/// The first second of one held note, left channel.
fn play(patch: &Fs1rState, note: u8) -> Vec<f32> {
    let mut dev = FsvrDevice::new();
    dev.set_state(patch);
    dev.send_note_on(0, note, 100);
    let (mut l, mut r) = (vec![0.0; 48_000], vec![0.0; 48_000]);
    dev.process(&mut l, &mut r);
    l
}

fn level_at(samples: &[f32], hz: f64) -> f64 {
    let (re, im) = (0u32..).zip(samples).fold((0.0, 0.0), |(re, im), (i, &x)| {
        let (sin, cos) = (TAU * hz * f64::from(i) / RATE).sin_cos();
        (re + f64::from(x) * cos, im + f64::from(x) * sin)
    });
    f64::hypot(re, im)
}

fn hz(note: f64) -> f64 {
    440.0 * 2f64.powf((note - 69.0) / 12.0)
}

#[test]
fn init_patches_play_in_tune() {
    for idx in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let name = Fs1rState::init_template_name(idx);
        // Without effects, since a chorus makes some partials weaker than others
        let mut patch = Fs1rState::init_template(idx);
        patch.set_part(0, 0x12, 0);
        patch.set_part(0, 0x13, 0);
        let sound = play(&patch, 60);
        // The bass is an octave down on purpose.
        let wanted = if name == "Deep FM Bass" { 48.0 } else { 60.0 };
        // The strongest partial around the wanted note, in steps of 10 cents
        let best = (-240..=240)
            .map(|step| f64::from(step) / 10.0)
            .max_by(|a, b| {
                let level = |x: &f64| level_at(&sound[8_000..40_000], hz(wanted + x));
                level(a).total_cmp(&level(b))
            })
            .unwrap();
        assert!(best.abs() <= 0.2, "{name} is {best} semitones off");
    }
}

#[test]
fn init_patches_are_about_equally_loud() {
    for idx in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let name = Fs1rState::init_template_name(idx);
        for note in [48, 60, 72] {
            let peak = play(&Fs1rState::init_template(idx), note)
                .iter()
                .fold(0.0f32, |a, x| a.max(x.abs()));
            let db = 20.0 * peak.log10();
            assert!(
                (-28.0..=-12.0).contains(&db),
                "{name}, note {note}: {db:.1} dBFS"
            );
        }
    }
}

#[test]
fn patches_saved_with_the_wrong_master_tuning_are_put_right() {
    let good = Fs1rState::init_template(0);
    let mut old = good.clone();
    (old.sys[0x00], old.sys[0x01], old.sys[0x06]) = (0, 64, 24);
    assert_eq!(
        Fs1rState::from_sysex_stream(&old.to_sysex_stream()),
        Some(good.clone())
    );
    // A tuning that somebody set stays.
    let mut tuned = good;
    tuned.sys[0x06] = 52;
    assert_eq!(
        Fs1rState::from_sysex_stream(&tuned.to_sysex_stream()),
        Some(tuned)
    );
}

/// The synth sets an effect's parameters when its type is chosen; the Init patches must have the same.
#[test]
fn init_patches_have_the_default_effects() {
    for idx in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let patch = Fs1rState::init_template(idx);
        let mut dev = FsvrDevice::new();
        let mut blank = patch.clone();
        for at in (0..0x58).chain([0x58, 0x5B, 0x5F]) {
            blank.set_perf_fx(at, 0);
        }
        dev.set_state(&blank);
        let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
        for at in [0x58, 0x5B, 0x5F] {
            let message = blank.clone().set_perf_fx(at, patch.perf_fx(at));
            dev.send_midi(&message);
            for _ in 0..40 {
                dev.process(&mut left, &mut right);
            }
        }
        let engine = dev.get_state();
        for at in 0..0x58 {
            let name = Fs1rState::init_template_name(idx);
            assert_eq!(
                patch.perf_fx(at),
                engine.perf_fx(at),
                "{name}, effect byte {at:#x}"
            );
        }
    }
}
