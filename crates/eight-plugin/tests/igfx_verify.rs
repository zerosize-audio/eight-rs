// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! End-to-end verification tests for the embedded `igfx-eight.igfx` neural preset generator.

use std::path::Path;
use std::sync::Arc;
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
        MODEL_BYTES.len() <= 2 * 1024 * 1024,
        "igfx-eight.igfx exceeds 2 MB cap: {} bytes",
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

/// What is left above 150 Hz half a second to a second into a held note, in dB against the hit.
fn layer_under_hit(patch: &Fs1rState) -> f32 {
    const RATE: f32 = 48_000.0;
    const BLOCK: usize = 480;
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(RATE.into());
    dev.set_state(patch);
    let (mut l, mut r) = (vec![0.0_f32; BLOCK], vec![0.0_f32; BLOCK]);
    for _ in 0..4 {
        dev.process(&mut l, &mut r);
    }
    dev.send_note_on(0, 60, 110);

    // Four one-pole high-passes take a low boom out: a kick may have one.
    let keep = (-std::f32::consts::TAU * 150.0 / RATE).exp();
    let mut poles = [0.0_f32; 4];
    let (mut hit, mut under) = (0.0_f32, vec![]);
    for block in 0..105 {
        dev.process(&mut l, &mut r);
        let (mut all, mut high) = (0.0, 0.0);
        for x in l.iter().zip(&r).map(|(l, r)| 0.5 * (l + r)) {
            let y = poles.iter_mut().fold(x, |x, low| {
                *low = x + (*low - x) * keep;
                x - *low
            });
            all += x * x;
            high += y * y;
        }
        hit = hit.max(all);
        if block >= 45 {
            under.push(high);
        }
    }
    let under = under.iter().sum::<f32>() / under.len() as f32;
    10.0 * (under / hit.max(1e-12) + 1e-12).log10()
}

#[test]
fn nothing_sounds_on_under_a_held_kick() {
    let model = IgfxModel::load_embedded();
    let mut rng = IgfxRng::new(0x0808_0909);
    let layers: Vec<f32> = (0..64)
        .map(|_| {
            let mut patch = Fs1rState::blank();
            let vals = model.generate(IgfxCategory::Kick, &mut rng);
            eight_core::igfx_map::apply_igfx_params_scoped(&mut patch, 0, &vals, 0);
            layer_under_hit(&patch)
        })
        .collect();
    let heard = layers.iter().filter(|&&db| db > -40.0).count();
    assert!(heard <= 3, "{heard} of 64 kicks ring on: {layers:.0?}");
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

            let dec = model.decode_latent(&x1);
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
