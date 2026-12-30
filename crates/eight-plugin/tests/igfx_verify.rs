// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! End-to-end verification tests for the embedded `igfx-eight.igfx` neural preset generator.

use std::path::Path;
use std::sync::{Arc, LazyLock};
use std::time::Instant;

use eight_core::igfx_map::{IGFX_PARAM_COUNT, extract_igfx_params, scope_range};
use eight_core::{Fs1rState, FsvrDevice};
use eight_plugin::editor::EditorUi;
use eight_plugin::engine::Shared;
use eight_plugin::igfx::{
    EXPECTED_SCHEMA_HASH, IgfxCategory, IgfxModel, IgfxRng, MODEL_BYTES, NUM_CATEGORIES,
    apply_igfx_to_patch,
};
use eight_plugin::params::EightParams;
use serde::Deserialize;

#[test]
fn embedded_model_loads_and_matches_schema() {
    assert!(
        MODEL_BYTES.len() <= 4 * 1024 * 1024,
        "igfx-eight.igfx exceeds 4 MB cap: {} bytes",
        MODEL_BYTES.len()
    );
    let model = IgfxModel::from_bytes(MODEL_BYTES).expect("CRC32 and format must be valid");
    model
        .verify_schema(EXPECTED_SCHEMA_HASH)
        .expect("schema hash must match igfx/param_manifest.json");
    assert_eq!(model.model_name, "igfx-eight");
    assert_eq!(model.num_categories, NUM_CATEGORIES);
    assert_eq!(model.params.len(), IGFX_PARAM_COUNT);
}

#[test]
fn amount_zero_preserves_patch_and_undo_restores_exact_state() {
    let shared = Arc::new(Shared::new());
    let params = Arc::new(EightParams::default());
    let mut ed = EditorUi::new(shared, params);
    let original = ed.patch.clone();

    // amount = 0.0 must be a complete no-op
    ed.igfx.amount = 0.0;
    ed.igfx.category = IgfxCategory::Bass;
    ed.apply_igfx();
    assert_eq!(ed.patch, original, "amount=0.0 must not mutate patch");
    assert!(ed.undo_stack.is_empty());

    // amount = 1.0 mutates patch and UNDO restores bit-identical state
    ed.igfx.amount = 1.0;
    ed.igfx.category = IgfxCategory::Pad;
    ed.apply_igfx();
    assert_ne!(ed.patch, original, "amount=1.0 must generate a new patch");
    assert_eq!(ed.undo_stack.len(), 1);

    ed.undo();
    assert_eq!(
        ed.patch, original,
        "UNDO must restore bit-identical pre-IGFX patch"
    );
}

#[test]
fn scope_isolation_respects_ops_filter_fx_boundaries() {
    let model = IgfxModel::load_embedded();
    let mut rng = IgfxRng::new(0x1234_5678_9ABC_DEF0);

    for scope_id in 1..=3 {
        let range = scope_range(scope_id);
        let mut patch = Fs1rState::init_template(0);
        let before = extract_igfx_params(&patch, 0);
        let changed = apply_igfx_to_patch(
            &model,
            &mut patch,
            0,
            IgfxCategory::Experimental,
            1.0,
            scope_id,
            &mut rng,
        );
        assert!(changed);
        let after = extract_igfx_params(&patch, 0);
        for (idx, (&b, &a)) in before.iter().zip(after.iter()).enumerate() {
            if !range.contains(&idx) {
                assert_eq!(
                    b, a,
                    "scope_id={scope_id} mutated out-of-scope param index {idx}: {b} -> {a}"
                );
            }
        }
    }
}

#[test]
fn all_17_categories_render_usable_audio_on_real_fsvr() {
    let model = IgfxModel::load_embedded();
    let mut rng = IgfxRng::new(0xCAFE_BABE_0000_0042);
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(48_000.0);
    dev.set_polyphony(16);
    dev.set_speed(0);
    dev.set_fx_bypass(false);

    let mut l = vec![0.0_f32; 256];
    let mut r = vec![0.0_f32; 256];
    let samples_per_cat = 6usize;
    let mut total_usable = 0usize;
    let mut min_cat_usable = samples_per_cat;

    for cat in IgfxCategory::ALL {
        let mut cat_usable = 0usize;
        for _ in 0..samples_per_cat {
            let mut patch = Fs1rState::blank();
            let vals = model.generate(cat, &mut rng);
            assert_eq!(vals.len(), IGFX_PARAM_COUNT);
            assert!(
                vals.iter().all(|v| v.is_finite()),
                "non-finite param in {cat:?}"
            );
            eight_core::igfx_map::apply_igfx_params_scoped(&mut patch, 0, &vals, 0);

            dev.all_notes_off();
            dev.set_state(&patch);
            for _ in 0..8 {
                dev.process(&mut l, &mut r);
            }

            let is_short_perc = matches!(
                cat,
                IgfxCategory::Kick
                    | IgfxCategory::Snare
                    | IgfxCategory::Percussion
                    | IgfxCategory::Hat
            );
            let notes: &[u8] = match cat {
                IgfxCategory::Bass => &[36],
                IgfxCategory::Pad | IgfxCategory::Ambient | IgfxCategory::Synth => {
                    &[57, 60, 64, 67]
                }
                _ if is_short_perc => &[48],
                _ => &[60],
            };
            for &note in notes {
                dev.send_note_on(0, note, 116);
            }

            let gate_blks = if is_short_perc { 14 } else { 188 };
            let total_blks = if is_short_perc { 60 } else { 250 };
            let mut peak = 0.0_f32;
            let mut sum_sq = 0.0_f64;
            let mut n = 0usize;
            for blk in 0..total_blks {
                if blk == gate_blks {
                    for &note in notes {
                        dev.send_note_off(0, note);
                    }
                }
                dev.process(&mut l, &mut r);
                for (&sl, &sr) in l.iter().zip(r.iter()) {
                    assert!(
                        sl.is_finite() && sr.is_finite(),
                        "non-finite audio in {cat:?}"
                    );
                    let m = f32::midpoint(sl, sr);
                    peak = peak.max(m.abs());
                    sum_sq += f64::from(m) * f64::from(m);
                    n += 1;
                }
            }
            let rms = (sum_sq / (n as f64)).sqrt() as f32;
            if peak >= 0.005 && rms >= 0.0012 {
                cat_usable += 1;
                total_usable += 1;
            }
        }
        if cat_usable < min_cat_usable {
            min_cat_usable = cat_usable;
        }
        assert!(
            cat_usable * 100 / samples_per_cat >= 66,
            "Category {cat:?} usability too low: {cat_usable}/{samples_per_cat}"
        );
    }

    let overall_rate = (total_usable as f64) / ((NUM_CATEGORIES * samples_per_cat) as f64);
    assert!(
        overall_rate >= 0.85,
        "Rust-generated real-FSVR overall usability too low: {overall_rate:.3} (min_cat={min_cat_usable}/{samples_per_cat})"
    );
}

const BLOCK: usize = 480;

/// The level of every 10 ms of a note on `patch`, in dB against the loudest: all of it, and what is
/// above 150 Hz. `gate` is how many of them the key is down.
fn note_levels(patch: &Fs1rState, gate: usize, blocks: usize) -> Vec<[f32; 2]> {
    const RATE: f32 = 48_000.0;
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(RATE.into());
    dev.set_state(patch);
    let (mut l, mut r) = (vec![0.0_f32; BLOCK], vec![0.0_f32; BLOCK]);
    for _ in 0..4 {
        dev.process(&mut l, &mut r);
    }
    dev.send_note_on(0, 60, 110);

    // Four one-pole high-passes take a low boom out: a kick may have one for a while.
    let keep = (-std::f32::consts::TAU * 150.0 / RATE).exp();
    let mut poles = [0.0_f32; 4];
    let powers: Vec<[f32; 2]> = (0..blocks)
        .map(|block| {
            if block == gate {
                dev.send_note_off(0, 60);
            }
            dev.process(&mut l, &mut r);
            let mut power = [0.0_f32; 2];
            for x in l.iter().zip(&r).map(|(l, r)| 0.5 * (l + r)) {
                let y = poles.iter_mut().fold(x, |x, low| {
                    *low = x + (*low - x) * keep;
                    x - *low
                });
                power[0] += x * x;
                power[1] += y * y;
            }
            power
        })
        .collect();
    let hit = powers.iter().fold(1e-12_f32, |hit, p| hit.max(p[0]));
    assert!(hit > 1e-3, "nothing sounds");
    let db = |power: f32| 10.0 * (power / hit + 1e-12).log10();
    powers.iter().map(|p| p.map(db)).collect()
}

fn loudest(levels: &[[f32; 2]], which: usize) -> f32 {
    levels.iter().map(|l| l[which]).fold(-120.0, f32::max)
}

fn generated(patch: &mut Fs1rState, part: usize, amount: f32, scope: u8, rng: &mut IgfxRng) {
    static MODEL: LazyLock<IgfxModel> = LazyLock::new(IgfxModel::load_embedded);
    let kick = IgfxCategory::Kick;
    assert!(apply_igfx_to_patch(
        &MODEL, patch, part, kick, amount, scope, rng
    ));
}

#[test]
fn nothing_sounds_on_under_or_after_a_kick() {
    let mut rng = IgfxRng::new(0x0808_0909);
    for (how, gate) in [("held", usize::MAX), ("short", 10)] {
        // Many of them: one in a hundred with a layer is one too many.
        let kicks: Vec<_> = (0..256)
            .map(|_| {
                let mut patch = Fs1rState::blank();
                generated(&mut patch, 0, 1.0, 0, &mut rng);
                patch
            })
            .collect();
        let levels: Vec<_> = std::thread::scope(|scope| {
            let work = |some| scope.spawn(move || levels_of(some, gate));
            let threads: Vec<_> = kicks.chunks(64).map(work).collect();
            threads
                .into_iter()
                .flat_map(|thread| thread.join().unwrap())
                .collect()
        });
        let ringing = |from: usize, which: usize, limit: f32| {
            let rings = |l: &&Vec<[f32; 2]>| loudest(&l[from..], which) > limit;
            levels.iter().filter(rings).count()
        };
        let (layer, tail) = (ringing(60, 1, -40.0), ringing(120, 0, -45.0));
        assert!(layer == 0, "{layer} of 256 {how} kicks have a layer");
        assert!(tail <= 1, "{tail} of 256 {how} kicks last over 1.2 s");
    }
}

fn levels_of(kicks: &[Fs1rState], gate: usize) -> Vec<Vec<[f32; 2]>> {
    let levels = |kick| note_levels(kick, gate, 200);
    kicks.iter().map(levels).collect()
}

/// The loudest frequency from 50 to 350 ms into a held `note`, and the share of the power under 250 Hz.
fn body(patch: &Fs1rState, note: u8) -> (f32, f32) {
    const RATE: f32 = 48_000.0;
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(RATE.into());
    dev.set_state(patch);
    let (mut l, mut r) = (vec![0.0_f32; 14_400], vec![0.0_f32; 14_400]);
    dev.process(&mut l[..2_400], &mut r[..2_400]);
    dev.send_note_on(0, note, 110);
    dev.process(&mut l[..2_400], &mut r[..2_400]);
    dev.process(&mut l, &mut r);

    // Every eighth of a semitone from 27 Hz, on every fourth sample.
    let mono: Vec<f32> = (l.chunks_exact(4).zip(r.chunks_exact(4)))
        .map(|(l, r)| l.iter().chain(r).sum())
        .collect();
    let len = mono.len() as f32;
    let power = |hz: f32| {
        let step = std::f32::consts::TAU * hz * 4.0 / RATE;
        let (re, im) = (mono.iter().enumerate()).fold((0.0, 0.0), |(re, im), (i, x)| {
            let window = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / len).cos();
            let (sin, cos) = (step * i as f32).sin_cos();
            (re + x * window * cos, im + x * window * sin)
        });
        re * re + im * im
    };
    let spectrum: Vec<_> = (0..640)
        .map(|i| 27.0 * (i as f32 / 96.0).exp2())
        .map(|hz| (hz, power(hz)))
        .collect();
    let (hz, _) = (spectrum.iter().copied())
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .expect("the spectrum has values");
    // The steps widen with the frequency, so each counts by its width.
    let sum = |up_to: f32| -> f32 {
        let under = spectrum.iter().filter(|s| s.0 < up_to);
        under.map(|s| s.0 * s.1).sum()
    };
    (hz, sum(250.0) / sum(f32::MAX).max(1e-12))
}

fn sounds(category: IgfxCategory, count: usize) -> Vec<Fs1rState> {
    let model = IgfxModel::load_embedded();
    let mut rng = IgfxRng::new(0x0F51);
    (0..count)
        .map(|_| {
            let mut patch = Fs1rState::blank();
            assert!(apply_igfx_to_patch(
                &model, &mut patch, 0, category, 1.0, 0, &mut rng
            ));
            patch
        })
        .collect()
}

#[test]
fn a_kick_is_low_and_keeps_its_pitch_on_every_key() {
    let kicks = sounds(IgfxCategory::Kick, 64);
    let low = |patch: &&Fs1rState| {
        let bodies = [36, 48, 60].map(|note| body(patch, note));
        let hz = bodies.map(|b| b.0);
        let range =
            hz.iter().copied().fold(0.0, f32::max) / hz.into_iter().fold(f32::MAX, f32::min);
        bodies.iter().all(|b| b.0 < 110.0 && b.1 > 0.7) && range < 1.4
    };
    let good = kicks.iter().filter(low).count();
    assert!(good >= 54, "only {good} of 64 kicks are kicks on every key");
}

/// dBFS over the first 200 ms, and the octaves the pitch falls from the start to its body.
fn punch(patch: &Fs1rState) -> (f32, f32) {
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(48_000.0);
    dev.set_state(patch);
    let (mut l, mut r) = (vec![0.0_f32; 14_400], vec![0.0_f32; 14_400]);
    dev.process(&mut l[..2_400], &mut r[..2_400]);
    dev.send_note_on(0, 48, 120);
    dev.process(&mut l, &mut r);
    let audio: Vec<f32> = l.iter().zip(&r).map(|(l, r)| 0.5 * (l + r)).collect();
    let top = audio.iter().fold(0.0_f32, |top, x| top.max(x.abs()));
    let on = audio.iter().position(|x| x.abs() > 0.1 * top).unwrap_or(0);
    let hit = &audio[on..audio.len().min(on + 9_600)];
    let power = hit.iter().map(|x| x * x).sum::<f32>() / hit.len() as f32;

    // One upward crossing per cycle, without what is above the body.
    let keep = (-std::f32::consts::TAU * 500.0 / 48_000.0).exp();
    let (mut a, mut b) = (0.0_f32, 0.0_f32);
    let (mut last, mut cycles) = (None, Vec::new());
    for (n, &x) in hit.iter().enumerate() {
        let before = b;
        a = x + (a - x) * keep;
        b = a + (b - a) * keep;
        if before < 0.0
            && b >= 0.0
            && let Some(since) = last.replace(n)
        {
            cycles.push((since, 48_000.0 / (n - since) as f32));
        }
    }
    let early = cycles.iter().filter(|c| c.0 < 1_440).map(|c| c.1);
    let mut late: Vec<f32> = cycles.iter().filter(|c| c.0 > 3_840).map(|c| c.1).collect();
    late.sort_by(f32::total_cmp);
    let end = late.get(late.len() / 2).copied().unwrap_or(f32::INFINITY);
    (
        10.0 * power.log10(),
        (early.fold(0.0, f32::max) / end).log2(),
    )
}

#[test]
fn kicks_hit_hard() {
    let mut hits: Vec<_> = sounds(IgfxCategory::Kick, 128).iter().map(punch).collect();
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (weakest, middle) = (hits[12].0, hits[64].0);
    let falling = hits.iter().filter(|hit| hit.1 > 1.0).count();
    assert!(middle > -15.0, "half of the kicks are under {middle:.1} dB");
    assert!(
        weakest > -20.0,
        "a tenth of the kicks are under {weakest:.1} dB"
    );
    assert!(
        falling >= 110,
        "the pitch of only {falling} of 128 kicks falls"
    );
}

#[test]
fn a_bass_sounds_in_the_bass_octaves() {
    let basses = sounds(IgfxCategory::Bass, 64);
    let deep = |patch: &&Fs1rState| {
        let (hz, under_250) = body(patch, 36);
        hz < 135.0 && under_250 > 0.7
    };
    let good = basses.iter().filter(deep).count();
    assert!(good >= 54, "only {good} of 64 basses are deep");
}

/// On a low key anything is a bass. This plays C4, 262 Hz, so only a sound an octave under the key
/// has anything below 250 Hz.
#[test]
fn a_bass_is_still_a_bass_from_the_middle_of_the_keyboard() {
    let basses = sounds(IgfxCategory::Bass, 128);
    let good = (basses.iter())
        .filter(|patch| body(patch, 60).1 > 0.15)
        .count();
    assert!(good >= 110, "only {good} of 128 basses are deep on C4");
}

/// Seconds from the key up until a chord held for 1.5 s has faded by 20 and by 40 dB, at most 12.
fn fade(patch: &Fs1rState) -> (f32, f32) {
    const RATE: usize = 48_000;
    const STEP: usize = RATE / 20;
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(RATE as f64);
    dev.set_state(patch);
    let (mut l, mut r) = (vec![0.0_f32; STEP], vec![0.0_f32; STEP]);
    let mut level = |dev: &mut FsvrDevice| {
        dev.process(&mut l, &mut r);
        let power: f32 = l.iter().chain(&r).map(|x| x * x).sum();
        10.0 * (power / (2 * STEP) as f32 + 1e-15).log10()
    };
    level(&mut dev);
    for note in [57, 60, 64] {
        dev.send_note_on(0, note, 100);
    }
    let held: Vec<f32> = (0..30).map(|_| level(&mut dev)).collect();
    let held = held[24..].iter().sum::<f32>() / 6.0;
    for note in [57, 60, 64] {
        dev.send_note_off(0, note);
    }
    let after: Vec<f32> = (0..240).map(|_| level(&mut dev)).collect();
    let until = |db: f32| {
        let last = after.iter().rposition(|&x| x > held - db);
        last.map_or(0.0, |i| (i + 1) as f32 / 20.0)
    };
    (until(20.0), until(40.0))
}

#[test]
fn pads_fade_slowly_and_end() {
    let pads = sounds(IgfxCategory::Pad, 128);
    let mut fades: Vec<_> = std::thread::scope(|scope| {
        let parts: Vec<_> = (pads.chunks(32))
            .map(|part| scope.spawn(|| part.iter().map(fade).collect::<Vec<_>>()))
            .collect();
        (parts.into_iter())
            .flat_map(|part| part.join().unwrap())
            .collect()
    });
    fades.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (quick, middle) = (fades[12].0, fades[64].0);
    let hang = fades.iter().filter(|f| f.1 >= 12.0).count();
    assert!(
        quick > 0.25,
        "a tenth of the pads are gone after {quick:.2} s"
    );
    assert!(
        middle > 0.7,
        "half of the pads are gone after {middle:.2} s"
    );
    assert_eq!(hang, 0, "pads still sound 12 s after the keys are up");
}

/// The level of a held C4 every 20 ms, in dB against its loudest.
fn held_level(patch: &Fs1rState) -> Vec<f32> {
    const STEP: usize = 960;
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(48_000.0);
    dev.set_state(patch);
    let (mut l, mut r) = (vec![0.0_f32; STEP], vec![0.0_f32; STEP]);
    dev.process(&mut l, &mut r);
    dev.send_note_on(0, 60, 100);
    let mut levels: Vec<f32> = (0..75)
        .map(|_| {
            dev.process(&mut l, &mut r);
            let power: f32 = l.iter().chain(&r).map(|x| x * x).sum();
            10.0 * (power / (2 * STEP) as f32 + 1e-15).log10()
        })
        .collect();
    let top = levels.iter().copied().fold(f32::MIN, f32::max);
    for x in &mut levels {
        *x -= top;
    }
    levels
}

/// Sounds to play sequences with: a held note starts at once and never starts again by itself.
#[test]
fn a_sequence_sound_has_no_rhythm_of_its_own() {
    let good = (sounds(IgfxCategory::Sequence, 128).iter())
        .filter(|patch| {
            let level = held_level(patch);
            let start = level.iter().position(|&x| x > -4.5).unwrap_or(75);
            let top = level.iter().position(|&x| x >= 0.0).unwrap_or(0);
            let (mut lowest, mut rise) = (0.0_f32, 0.0_f32);
            for &x in level[top..].iter().take_while(|&&x| x > -35.0) {
                rise = rise.max(x - lowest);
                lowest = lowest.min(x);
            }
            start <= 2 && rise < 3.0
        })
        .count();
    assert!(good >= 110, "only {good} of 128 are ready for a sequence");
}

/// A performance with two pads, on parts 1 and 2.
fn two_pads() -> Fs1rState {
    let mut patch = Fs1rState::init_template(1);
    let pad = patch.voices[0];
    patch.voices[1] = pad;
    for at in 0..52 {
        let value = patch.part(0, at);
        patch.set_part(1, at, value);
    }
    patch
}

#[test]
fn a_new_sound_replaces_the_other_parts() {
    let mut rng = IgfxRng::new(0x0101_0202);
    for part in 0..4 {
        let mut patch = two_pads();
        assert!(loudest(&note_levels(&patch, 200, 200)[100..], 1) > -20.0);
        patch.set_part(part, 0x0F, 100); // a key range the note isn't in
        patch.set_part(part, 0x04, 4); // and a channel it isn't on
        generated(&mut patch, part, 1.0, 0, &mut rng);
        let levels = note_levels(&patch, 200, 200);
        assert!(loudest(&levels[60..], 1) < -40.0, "part {}", part + 1);
        let on = (0..4).filter(|&p| patch.part(p, 0x04) != 0x7F);
        assert_eq!(on.collect::<Vec<_>>(), [part]);
    }
}

#[test]
fn a_change_to_a_sound_keeps_the_other_parts() {
    let mut rng = IgfxRng::new(0x0303_0404);
    for (amount, scope) in [(0.5, 0), (1.0, 1), (1.0, 2), (1.0, 3)] {
        let mut patch = two_pads();
        generated(&mut patch, 0, amount, scope, &mut rng);
        let before = two_pads();
        assert_eq!(patch.voices[1], before.voices[1]);
        assert!((0..52).all(|at| patch.part(1, at) == before.part(1, at)));
    }
}

#[test]
fn pitched_sounds_play_the_note_that_was_pressed() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../igfx/param_manifest.json")).unwrap();
    let params = manifest["params"].as_array().unwrap();
    assert_eq!(params.len(), IGFX_PARAM_COUNT);
    let index = |id: &str| params.iter().position(|p| p["id"] == id).unwrap();
    let shifts = [index("part.note_shift"), index("voice.note_shift")];
    let settles = index("voice.peg.l3");

    let model = IgfxModel::load_embedded();
    let mut rng = IgfxRng::new(0x0440_0440);
    for cat in [
        IgfxCategory::Synth,
        IgfxCategory::Bass,
        IgfxCategory::Pad,
        IgfxCategory::Lead,
        IgfxCategory::Keys,
    ] {
        let current = extract_igfx_params(&Fs1rState::init_template(0), 0);
        for amount in [1.0, 0.5] {
            let off = (0..512)
                .map(|_| model.generate_blended(cat, amount, 0, &current, &mut rng))
                .filter(|vals| {
                    // Whole octaves, and a pitch envelope that ends at no shift.
                    shifts.iter().any(|&i| vals[i] % 12.0 != 0.0)
                        || (vals[settles] - 50.0).abs() > 1.0
                })
                .count();
            assert_eq!(off, 0, "{cat:?} sounds out of tune at amount {amount}");
        }
    }
}

#[derive(Deserialize)]
struct ParityFile {
    schema_hash: String,
    cases: Vec<ParityCase>,
}

#[derive(Deserialize)]
struct ParityCase {
    cat_id: usize,
    z0: Vec<f32>,
    x1: Vec<f32>,
    decoded: Vec<f32>,
}

#[test]
fn python_vs_rust_numerical_parity_and_inference_latency() {
    let model = IgfxModel::load_embedded();
    let mut scratch = model.make_scratch();

    // Verify latency (strict < 2.0 ms target in release; generous guard in debug)
    let mut rng = IgfxRng::new(77);
    let warmup = model.generate_with_scratch(IgfxCategory::Synth, 1.0, &mut rng, &mut scratch);
    assert_eq!(warmup.len(), IGFX_PARAM_COUNT);
    let runs = 50usize;
    let t0 = Instant::now();
    for i in 0..runs {
        let cat = IgfxCategory::ALL[i % NUM_CATEGORIES];
        let _ = model.generate_with_scratch(cat, 1.0, &mut rng, &mut scratch);
    }
    let avg_ms = t0.elapsed().as_secs_f64() * 1000.0 / (runs as f64);
    assert!(avg_ms.is_finite() && avg_ms > 0.0);
    #[cfg(not(debug_assertions))]
    assert!(
        avg_ms < 2.0,
        "IGFX release inference too slow: {avg_ms:.3} ms/preset (limit 2.0 ms)"
    );

    // Check numerical parity against `.igfx-factory/parity_vectors.json` when present on disk
    let parity_path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.igfx-factory/parity_vectors.json");
    if let Ok(raw) = std::fs::read_to_string(&parity_path) {
        let pf: ParityFile = serde_json::from_str(&raw).expect("valid parity_vectors.json");
        assert_eq!(
            pf.schema_hash,
            format!("0x{:016X}", model.schema_hash),
            "parity vector schema_hash mismatch"
        );
        let mut max_x1_err = 0.0_f32;
        for case in &pf.cases {
            let cat = IgfxCategory::from_index(case.cat_id).expect("valid category");
            let x1 = model.sample_latent_from_noise(&case.z0, cat, &mut scratch);
            for (&a, &b) in x1.iter().zip(case.x1.iter()) {
                max_x1_err = max_x1_err.max((a - b).abs());
            }

            // The same latents for both: a value halfway between two steps may round either way
            // after a difference in the last bit, and `max_x1_err` covers the network.
            let dec = model.decode_latent(&case.x1);
            for (i, (&a, &b)) in dec.iter().zip(case.decoded.iter()).enumerate() {
                assert!(
                    (a - b).abs() <= 1e-3,
                    "decoded param {i} mismatch in cat {}: rust={a} py={b}",
                    case.cat_id
                );
            }
        }
        assert!(
            max_x1_err <= 1e-3,
            "ODE x1 parity error too high: {max_x1_err}"
        );
    }
}
