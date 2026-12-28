// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Canonical bidirectional 1:1 mapping between all 263 active Yamaha FS1R synthesis
//! parameters (`igfx/param_manifest.json`) and [`Fs1rState`].
//!
//! Exposes the full FS1R sound-design engine:
//! - Scope 1 (`OPS`, `0..216`): Voice Common (all 88 algorithms, feedback, transpose),
//!   Part Play (mono/poly, portamento, V/U balance, pan LFO), full 4-stage Pitch EG,
//!   all 8 independent Voiced Operators (spectral form, fixed/ratio mode, coarse/fine,
//!   formant transpose, key sync, detune, skirt, bandwidth/resonance, level, 4-stage Amp EG,
//!   per-operator Frequency EG), and all 8 independent Unvoiced Formant Noise Operators.
//! - Scope 2 (`FILTER`, `216..240`): Voice Filter (6 modes, cutoff, resonance, input drive,
//!   key tracking), full Filter EG, and independent dual LFO1 + LFO2 with automatic operator
//!   AMS/PMS/FMS sensitivity routing.
//! - Scope 3 (`FX`, `240..263`): YSS236 Reverb (17 types), Variation (29 types), Insertion FX
//!   (41 types with switch, level, dry/wet, and rev/var sends), and full 3-Band Master
//!   Parametric EQ (gain, frequency, Q, and low/high shelf-peak shapes).
//!
//! Shared identically by the headless training harness (`examples/igfx_harness.rs`)
//! and the shipped plugin runtime (`eight-plugin::igfx`).

use crate::FsvrDevice;
use crate::patch::Fs1rState;
use crate::sysex::decode_algorithm;

/// Number of active (`randomize: true`) parameters in `igfx/param_manifest.json`.
pub const IGFX_PARAM_COUNT: usize = 263;

/// Expected FNV-1a 64-bit schema hash of `igfx/param_manifest.json`.
pub const IGFX_SCHEMA_HASH: u64 = 0x49A5_6B9B_C839_2966;

/// UI scope labels matching `HOME` and `igfx/param_manifest.json`.
pub const IGFX_SCOPES: [&str; 4] = ["ALL", "OPS", "FILTER", "FX"];

/// Scope boundary index ranges `(start..end)` for `OPS`, `FILTER`, and `FX`.
pub const IGFX_SCOPE_OPS: std::ops::Range<usize> = 0..216;
pub const IGFX_SCOPE_FILTER: std::ops::Range<usize> = 216..240;
pub const IGFX_SCOPE_FX: std::ops::Range<usize> = 240..263;

const VOICED_BASE: usize = 16;
const VOICED_STRIDE: usize = 18;
const UNVOICED_BASE: usize = 160;
const UNVOICED_STRIDE: usize = 7;

#[inline]
fn clamp_u8(v: f32, lo: u8, hi: u8) -> u8 {
    if !v.is_finite() {
        return lo;
    }
    v.round().clamp(f32::from(lo), f32::from(hi)) as u8
}

/// Extracts all 263 active IGFX parameter values from `state` for `part` (`0..4`)
/// in exact `igfx/param_manifest.json` order.
#[must_use]
pub fn extract_igfx_params(state: &Fs1rState, part: usize) -> Vec<f32> {
    let p = part.min(3);
    let mut out = Vec::with_capacity(IGFX_PARAM_COUNT);

    // ---- Scope 1: OPS (0..216) ----
    // Voice Common + Part Play + Full Pitch EG (0..16)
    let fs1r_peg_range = state.voice(p, 0x3B) & 3;
    let peg_range_ordered = 3u8.saturating_sub(fs1r_peg_range);
    let part_mono = u8::from((state.part(p, 0x05) & 1) == 0);
    let porta_on = state.part(p, 0x24) & 1;

    out.extend_from_slice(&[
        f32::from(state.voice(p, 0x2C).min(87)),
        f32::from(state.voice(p, 0x3D).min(7)),
        f32::from(state.voice(p, 0x1E).min(48)),
        f32::from(part_mono),
        f32::from(porta_on),
        f32::from(state.part(p, 0x25).min(96)),
        f32::from(state.part(p, 0x0A).min(127)),
        f32::from(state.part(p, 0x29).min(64)),
        f32::from(peg_range_ordered),
        f32::from(state.voice(p, 0x1F).min(100)),
        f32::from(state.voice(p, 0x20).min(100)),
        f32::from(state.voice(p, 0x21).min(100)),
        f32::from(state.voice(p, 0x22).min(100)),
        f32::from(state.voice(p, 0x23).min(85)),
        f32::from(state.voice(p, 0x24).min(85)),
        f32::from(state.voice(p, 0x25).min(85)),
    ]);

    // All 8 Independent Voiced Operators (16..160)
    for o in 0..8usize {
        out.extend_from_slice(&[
            f32::from(state.op_bits(p, o, 4, 0, 3)),
            f32::from(state.op_bits(p, o, 5, 6, 1)),
            f32::from(state.op(p, o, 1).min(31)),
            f32::from(state.op(p, o, 2).min(99)),
            f32::from(state.op_bits(p, o, 0, 0, 6).min(48)),
            f32::from(state.op_bits(p, o, 0, 6, 1)),
            f32::from(state.op(p, o, 7).min(30)),
            f32::from(state.op_bits(p, o, 5, 3, 3)),
            f32::from(state.op(p, o, 6).min(99)),
            f32::from(state.op(p, o, 22).min(99)),
            f32::from(state.op(p, o, 16).min(82)),
            f32::from(state.op(p, o, 17).min(90)),
            f32::from(state.op(p, o, 13).min(99)),
            f32::from(state.op(p, o, 18).min(90)),
            f32::from(state.op(p, o, 14).min(99)),
            f32::from(state.op(p, o, 19).min(88)),
            f32::from(state.op(p, o, 8).min(100)),
            f32::from(state.op(p, o, 10).min(85)),
        ]);
    }

    // All 8 Independent Unvoiced Formant Operators (160..216)
    for u in 0..8usize {
        out.extend_from_slice(&[
            f32::from(state.op_bits(p, u, 36, 0, 5)),
            f32::from(state.op(p, u, 39).min(99)),
            f32::from(state.op_bits(p, u, 41, 3, 3)),
            f32::from(state.op(p, u, 46).min(99)),
            f32::from(state.op(p, u, 52).min(80)),
            f32::from(state.op(p, u, 53).min(88)),
            f32::from(state.op(p, u, 50).min(99)),
        ]);
    }

    // ---- Scope 2: FILTER (216..240) ----
    out.extend_from_slice(&[
        f32::from(u8::from(state.part(p, 0x07) != 0)),
        f32::from(state.voice(p, 0x54).min(5)),
        f32::from(state.voice(p, 0x57).clamp(10, 127)),
        f32::from(state.voice(p, 0x55).min(112)),
        f32::from(state.voice(p, 0x5D).clamp(4, 24)),
        f32::from(state.voice(p, 0x5B).min(127)),
        f32::from(state.voice(p, 0x64).min(127)),
        f32::from(state.voice(p, 0x65).min(100)),
        f32::from(state.voice(p, 0x66).min(100)),
        f32::from(state.voice(p, 0x68).min(100)),
        f32::from(state.voice(p, 0x69).min(82)),
        f32::from(state.voice(p, 0x6A).min(88)),
        f32::from(state.voice(p, 0x6C).min(84)),
        f32::from(state.voice(p, 0x10).min(5)),
        f32::from(state.voice(p, 0x11).min(99)),
        f32::from(state.voice(p, 0x12).min(70)),
        f32::from(state.voice(p, 0x15).min(99)),
        f32::from(state.voice(p, 0x16).min(99)),
        f32::from(state.voice(p, 0x17).min(99)),
        f32::from(state.voice(p, 0x59).min(99)),
        f32::from(state.voice(p, 0x18).min(5)),
        f32::from(state.voice(p, 0x1C).min(3)),
        f32::from(state.voice(p, 0x19).min(127)),
        f32::from(state.voice(p, 0x5A).min(99)),
    ]);

    // ---- Scope 3: FX (240..263) ----
    let rev_mix = u8::midpoint(state.perf_fx(0x5A).min(108), state.part(p, 0x13).min(108));
    let var_mix = u8::midpoint(state.perf_fx(0x5D).min(108), state.part(p, 0x12).min(108));
    let ins_dw = (state.perf_fx_wide(0x4A) & 0x7F).clamp(1, 127) as u8;

    out.extend_from_slice(&[
        f32::from(state.perf_fx(0x58).min(16)),
        f32::from(rev_mix),
        f32::from(state.perf_fx(0x59).clamp(16, 112)),
        f32::from(state.perf_fx(0x5B).min(28)),
        f32::from(var_mix),
        f32::from(state.perf_fx(0x5E).min(96)),
        f32::from(u8::from((state.part(p, 0x14) & 1) != 0)),
        f32::from(state.perf_fx(0x5F).min(40)),
        f32::from(state.perf_fx(0x63).clamp(64, 127)),
        f32::from(ins_dw),
        f32::from(state.perf_fx(0x61).min(108)),
        f32::from(state.perf_fx(0x62).min(108)),
        f32::from(state.perf_fx(0x64).clamp(52, 76)),
        f32::from(state.perf_fx(0x65).clamp(4, 40)),
        f32::from(state.perf_fx(0x66).clamp(1, 60)),
        f32::from(state.perf_fx(0x67) & 1),
        f32::from(state.perf_fx(0x68).clamp(52, 76)),
        f32::from(state.perf_fx(0x69).clamp(14, 54)),
        f32::from(state.perf_fx(0x6A).clamp(1, 60)),
        f32::from(state.perf_fx(0x6B).clamp(52, 76)),
        f32::from(state.perf_fx(0x6C).clamp(28, 58)),
        f32::from(state.perf_fx(0x6D).clamp(1, 60)),
        f32::from(state.perf_fx(0x6E) & 1),
    ]);

    debug_assert_eq!(out.len(), IGFX_PARAM_COUNT);
    out
}

/// Applies all 263 active IGFX parameters to `state` for `part` (`0..4`), restricted to
/// `scope_id` (`0` = ALL, `1` = OPS, `2` = FILTER, `3` = FX).
#[allow(clippy::similar_names)]
pub fn apply_igfx_params_scoped(state: &mut Fs1rState, part: usize, values: &[f32], scope_id: u8) {
    if values.len() < IGFX_PARAM_COUNT {
        return;
    }
    let p = part.min(3);

    // ---- Scope 1: OPS (0..216) ----
    if scope_id == 0 || scope_id == 1 {
        let alg = clamp_u8(values[0], 0, 87);
        let fb = clamp_u8(values[1], 0, 7);
        let transpose = clamp_u8(values[2], 0, 48);
        let part_mono = u8::from(values[3] >= 0.5);
        let porta_on = u8::from(values[4] >= 0.5);
        let porta_time = clamp_u8(values[5], 0, 96);
        let vu_bal = clamp_u8(values[6], 0, 127);
        let pan_lfo = clamp_u8(values[7], 0, 64);

        let peg_range_ordered = clamp_u8(values[8], 0, 3);
        let peg_l0 = clamp_u8(values[9], 0, 100);
        let peg_l1 = clamp_u8(values[10], 0, 100);
        let peg_l2 = clamp_u8(values[11], 0, 100);
        let peg_l4 = clamp_u8(values[12], 0, 100);
        let mut peg_t1 = clamp_u8(values[13], 0, 85);
        let peg_t2 = clamp_u8(values[14], 0, 85);
        let peg_t3 = clamp_u8(values[15], 0, 85);

        // Guard against FSVR PEGTIME[0]==255 stage-0 skip whenever pitch sweeps from L0.
        if peg_l0.abs_diff(50) > 1 && peg_t1 == 0 {
            peg_t1 = 1;
        }

        state.set_voice(p, 0x2C, alg);
        state.set_voice(p, 0x3D, fb);
        state.set_voice(p, 0x1E, transpose);

        state.set_part(p, 0x05, 1u8.saturating_sub(part_mono)); // 0=MONO, 1=POLY
        state.set_part(p, 0x24, if porta_on != 0 { 3 } else { 0 }); // full-time portamento when enabled
        state.set_part(p, 0x25, porta_time);
        state.set_part(p, 0x0A, vu_bal);
        state.set_part(p, 0x29, pan_lfo);

        // Pitch EG (L3 at 0x3E stays 50 = concert pitch so sustained notes stay in tune)
        state.set_voice(p, 0x3B, 3u8.saturating_sub(peg_range_ordered));
        state.set_voice(p, 0x1F, peg_l0);
        state.set_voice(p, 0x20, peg_l1);
        state.set_voice(p, 0x21, peg_l2);
        state.set_voice(p, 0x22, peg_l4);
        state.set_voice(p, 0x3E, 50);
        state.set_voice(p, 0x23, peg_t1);
        state.set_voice(p, 0x24, peg_t2);
        state.set_voice(p, 0x25, peg_t3);
        state.set_voice(p, 0x26, 20);

        let topo = decode_algorithm(usize::from(alg));
        let mut max_car_lvl = 0u8;
        let mut first_carrier = 0usize;
        let mut found_carrier = false;

        // All 8 Independent Voiced Operators (16..160)
        for o in 0..8usize {
            let b = VOICED_BASE + o * VOICED_STRIDE;
            let form = clamp_u8(values[b], 0, 7);
            let fixed = u8::from(values[b + 1] >= 0.5);
            let coarse = clamp_u8(values[b + 2], 0, 31);
            let fine = clamp_u8(values[b + 3], 0, 99);
            let op_trans = clamp_u8(values[b + 4], 0, 48);
            let keysync = u8::from(values[b + 5] >= 0.5);
            let detune = clamp_u8(values[b + 6], 0, 30);
            let skirt = clamp_u8(values[b + 7], 0, 7);
            let bw = clamp_u8(values[b + 8], 0, 99);
            let level = clamp_u8(values[b + 9], 0, 99);
            let atk = clamp_u8(values[b + 10], 0, 82);
            let dec1 = clamp_u8(values[b + 11], 0, 90);
            let l2 = clamp_u8(values[b + 12], 0, 99);
            let dec2 = clamp_u8(values[b + 13], 0, 90);
            let sus = clamp_u8(values[b + 14], 0, 99);
            let rel = clamp_u8(values[b + 15], 0, 88);
            let feg_init = clamp_u8(values[b + 16], 0, 100);
            let feg_t = clamp_u8(values[b + 17], 0, 85);

            if (topo.carriers & (1u8 << o)) != 0 {
                if !found_carrier {
                    first_carrier = o;
                    found_carrier = true;
                }
                max_car_lvl = max_car_lvl.max(level);
            }

            state.set_op(p, o, 0, (keysync << 6) | (op_trans & 0x3F));
            state.set_op(p, o, 1, coarse);
            state.set_op(p, o, 2, fine);
            state.set_op_bits(p, o, 4, 0, 3, form);
            state.set_op_bits(p, o, 5, 6, 1, fixed);
            state.set_op_bits(p, o, 5, 3, 3, skirt);
            state.set_op(p, o, 6, bw);
            state.set_op(p, o, 7, detune);
            // Per-op Frequency EG: sweeps linearly from `feg_init` to 0 (50) at time `feg_t`
            state.set_op(p, o, 8, feg_init);
            state.set_op(p, o, 9, 50);
            state.set_op(p, o, 10, feg_t);
            state.set_op(p, o, 11, 0);
            // 4-stage Amplitude EG
            state.set_op(p, o, 12, 99); // L1 full peak
            state.set_op(p, o, 13, l2);
            state.set_op(p, o, 14, sus);
            state.set_op(p, o, 15, 0); // L4 release to silence
            state.set_op(p, o, 16, atk);
            state.set_op(p, o, 17, dec1);
            state.set_op(p, o, 18, dec2);
            state.set_op(p, o, 19, rel);
            state.set_op(p, o, 20, 0); // no hold lag
            state.set_op(p, o, 22, level);
            state.set_op_bits(p, o, 33, 0, 4, 7); // neutral velocity response
        }

        // All 8 Independent Unvoiced Formant Operators (160..216)
        let mut max_unv_lvl = 0u8;
        for u in 0..8usize {
            let b = UNVOICED_BASE + u * UNVOICED_STRIDE;
            let coarse = clamp_u8(values[b], 0, 31);
            let bw = clamp_u8(values[b + 1], 0, 99);
            let res = clamp_u8(values[b + 2], 0, 7);
            let level = clamp_u8(values[b + 3], 0, 99);
            let atk = clamp_u8(values[b + 4], 0, 80);
            let dec = clamp_u8(values[b + 5], 0, 88);
            let sus = clamp_u8(values[b + 6], 0, 99);
            let skirt = (bw / 14).min(7);

            max_unv_lvl = max_unv_lvl.max(level);

            state.set_op_bits(p, u, 36, 5, 2, 2); // Formant unvoiced mode
            state.set_op_bits(p, u, 36, 0, 5, coarse);
            state.set_op(p, u, 37, ((u * 17) % 96) as u8);
            state.set_op(p, u, 39, bw);
            state.set_op_bits(p, u, 41, 0, 3, skirt);
            state.set_op_bits(p, u, 41, 3, 3, res);
            state.set_op(p, u, 46, level);
            state.set_op(p, u, 48, 99); // L1 full
            state.set_op(p, u, 49, u8::midpoint(99, sus)); // L2
            state.set_op(p, u, 50, sus); // L3 sustain
            state.set_op(p, u, 51, 0); // L4 silence
            state.set_op(p, u, 52, atk);
            state.set_op(p, u, 53, dec);
            state.set_op(p, u, 54, dec);
            state.set_op(p, u, 55, dec.min(76));
            state.set_op_bits(p, u, 58, 0, 4, 7);
        }

        // Only rescue completely silent patches (both voiced carriers and unvoiced ops off)
        if max_car_lvl < 40 && max_unv_lvl < 40 {
            state.set_op(p, first_carrier, 22, 92);
        }
    }

    // ---- Scope 2: FILTER (216..240) ----
    if scope_id == 0 || scope_id == 2 {
        let flt_on = u8::from(values[216] >= 0.5);
        let flt_type = clamp_u8(values[217], 0, 5);
        let mut flt_cut = clamp_u8(values[218], 10, 127);
        if flt_type == 3 && flt_cut > 102 {
            flt_cut = 102;
        }
        let flt_res = clamp_u8(values[219], 0, 112);
        let flt_gain = clamp_u8(values[220], 4, 24);
        let flt_kbd = clamp_u8(values[221], 0, 127);
        let feg_depth = clamp_u8(values[222], 0, 127);
        let feg_l0 = clamp_u8(values[223], 0, 100);
        let feg_l1 = clamp_u8(values[224], 0, 100);
        let feg_l3 = clamp_u8(values[225], 0, 100);
        let feg_t1 = clamp_u8(values[226], 0, 82);
        let feg_t2 = clamp_u8(values[227], 0, 88);
        let feg_t4 = clamp_u8(values[228], 0, 84);

        let lfo1_wave = clamp_u8(values[229], 0, 5);
        let lfo1_speed = clamp_u8(values[230], 0, 99);
        let lfo1_delay = clamp_u8(values[231], 0, 70);
        let lfo1_pmd = clamp_u8(values[232], 0, 99);
        let lfo1_amd = clamp_u8(values[233], 0, 99);
        let lfo1_fmd = clamp_u8(values[234], 0, 99);
        let lfo1_flt = clamp_u8(values[235], 0, 99);
        let lfo2_wave = clamp_u8(values[236], 0, 5);
        let lfo2_phase = clamp_u8(values[237], 0, 3);
        let lfo2_speed = clamp_u8(values[238], 0, 127);
        let lfo2_flt = clamp_u8(values[239], 0, 99);

        state.set_part(p, 0x07, flt_on);
        state.set_voice(p, 0x54, flt_type);
        state.set_voice(p, 0x57, flt_cut);
        state.set_voice(p, 0x55, flt_res);
        state.set_voice(p, 0x5D, flt_gain);
        state.set_voice(p, 0x5B, flt_kbd);
        state.set_voice(p, 0x64, feg_depth);
        state.set_voice(p, 0x65, feg_l0);
        state.set_voice(p, 0x66, feg_l1);
        state.set_voice(p, 0x67, u8::midpoint(feg_l1, feg_l3));
        state.set_voice(p, 0x68, feg_l3);
        state.set_voice(p, 0x69, feg_t1);
        state.set_voice(p, 0x6A, feg_t2);
        state.set_voice(p, 0x6B, feg_t2);
        state.set_voice(p, 0x6C, feg_t4);

        state.set_voice(p, 0x10, lfo1_wave);
        state.set_voice(p, 0x11, lfo1_speed);
        state.set_voice(p, 0x12, lfo1_delay);
        state.set_voice(p, 0x13, 1); // LFO1 key sync ON
        state.set_voice(p, 0x15, lfo1_pmd);
        state.set_voice(p, 0x16, lfo1_amd);
        state.set_voice(p, 0x17, lfo1_fmd);
        state.set_voice(p, 0x59, lfo1_flt);
        state.set_voice(p, 0x18, lfo2_wave);
        state.set_voice(p, 0x19, lfo2_speed);
        state.set_voice(p, 0x1C, lfo2_phase);
        state.set_voice(p, 0x1D, 1); // LFO2 key sync ON
        state.set_voice(p, 0x5A, lfo2_flt);

        // Auto-wire operator AMS/PMS/FMS sensitivity whenever LFO1 AMD/PMD/FMD is active.
        let ams = if lfo1_amd > 8 {
            ((u16::from(lfo1_amd) * 7 + 49) / 99).clamp(1, 7) as u8
        } else {
            0
        };
        let pms = if lfo1_pmd > 8 {
            ((u16::from(lfo1_pmd) * 7 + 49) / 99).clamp(1, 7) as u8
        } else {
            0
        };
        let fms = if lfo1_fmd > 8 {
            ((u16::from(lfo1_fmd) * 7 + 49) / 99).clamp(1, 7) as u8
        } else {
            0
        };
        for o in 0..8 {
            state.set_op_bits(p, o, 33, 4, 3, ams);
            state.set_op_bits(p, o, 31, 0, 3, pms);
            state.set_op_bits(p, o, 32, 4, 3, fms);
            state.set_op_bits(p, o, 60, 4, 3, ams);
            state.set_op_bits(p, o, 59, 4, 3, fms);
        }
    }

    // ---- Scope 3: FX (240..263) ----
    if scope_id == 0 || scope_id == 3 {
        let rev_type = clamp_u8(values[240], 0, 16);
        let rev_mix = clamp_u8(values[241], 0, 108);
        let rev_pan = clamp_u8(values[242], 16, 112);
        let var_type = clamp_u8(values[243], 0, 28);
        let var_mix = clamp_u8(values[244], 0, 108);
        let var_to_rev = clamp_u8(values[245], 0, 96);
        let ins_on = u8::from(values[246] >= 0.5);
        let ins_type = clamp_u8(values[247], 0, 40);
        let ins_level = clamp_u8(values[248], 64, 127);
        let ins_drywet = clamp_u8(values[249], 1, 127);
        let ins_to_rev = clamp_u8(values[250], 0, 108);
        let ins_to_var = clamp_u8(values[251], 0, 108);

        state.set_perf_fx(0x58, rev_type);
        state.set_perf_fx(0x59, rev_pan);
        state.set_perf_fx(0x5A, rev_mix);
        state.set_part(p, 0x13, rev_mix);

        state.set_perf_fx(0x5B, var_type);
        state.set_perf_fx(0x5D, var_mix);
        state.set_perf_fx(0x5E, var_to_rev);
        state.set_part(p, 0x12, var_mix);

        state.set_part(p, 0x14, ins_on);
        state.set_perf_fx(0x5F, ins_type);
        state.set_perf_fx(0x60, 64); // centered insertion pan
        state.set_perf_fx(0x61, ins_to_rev);
        state.set_perf_fx(0x62, ins_to_var);
        state.set_perf_fx(0x63, ins_level);
        state.set_perf_fx_wide(0x4A, u16::from(ins_drywet));

        state.set_perf_fx(0x64, clamp_u8(values[252], 52, 76));
        state.set_perf_fx(0x65, clamp_u8(values[253], 4, 40));
        state.set_perf_fx(0x66, clamp_u8(values[254], 1, 60));
        state.set_perf_fx(0x67, u8::from(values[255] >= 0.5));
        state.set_perf_fx(0x68, clamp_u8(values[256], 52, 76));
        state.set_perf_fx(0x69, clamp_u8(values[257], 14, 54));
        state.set_perf_fx(0x6A, clamp_u8(values[258], 1, 60));
        state.set_perf_fx(0x6B, clamp_u8(values[259], 52, 76));
        state.set_perf_fx(0x6C, clamp_u8(values[260], 28, 58));
        state.set_perf_fx(0x6D, clamp_u8(values[261], 1, 60));
        state.set_perf_fx(0x6E, u8::from(values[262] >= 0.5));
    }
}

/// Builds a copy of `state` with Reverb, Variation, and Insertion types zeroed so that a
/// subsequent `fx_sync_sysex(state)` sequence triggers `Effects::sync` type-change ROM default
/// loading for every non-zero FX algorithm.
#[must_use]
pub fn state_with_zeroed_fx_types(state: &Fs1rState) -> Fs1rState {
    let mut cleared = state.clone();
    cleared.set_perf_fx(0x58, 0);
    cleared.set_perf_fx(0x5B, 0);
    cleared.set_perf_fx(0x5F, 0);
    cleared
}

/// Builds the exact `SysEx` sequence needed after `set_state(&state_with_zeroed_fx_types(state))`
/// so FSVR loads authentic YSS236 ROM default sub-parameters for every chosen Reverb, Variation,
/// and Insertion FX algorithm while preserving return levels, sends, and Insertion dry/wet mix.
#[must_use]
pub fn fx_sync_sysex(state: &Fs1rState) -> Vec<[u8; 10]> {
    let mut tmp = state.clone();
    let rev_t = state.perf_fx(0x58);
    let rev_p = state.perf_fx(0x59);
    let rev_r = state.perf_fx(0x5A);
    let var_t = state.perf_fx(0x5B);
    let var_r = state.perf_fx(0x5D);
    let var_to_rev = state.perf_fx(0x5E);
    let ins_t = state.perf_fx(0x5F);
    let ins_dw = (state.perf_fx_wide(0x4A) & 0x7F).clamp(1, 127);
    let ins_to_rev = state.perf_fx(0x61);
    let ins_to_var = state.perf_fx(0x62);
    let ins_lvl = state.perf_fx(0x63);

    let mut msgs = Vec::with_capacity(11);
    msgs.push(tmp.set_perf_fx(0x58, rev_t));
    msgs.push(tmp.set_perf_fx(0x59, rev_p));
    msgs.push(tmp.set_perf_fx(0x5A, rev_r));
    msgs.push(tmp.set_perf_fx(0x5B, var_t));
    msgs.push(tmp.set_perf_fx(0x5D, var_r));
    msgs.push(tmp.set_perf_fx(0x5E, var_to_rev));
    msgs.push(tmp.set_perf_fx(0x5F, ins_t));
    // Skip overriding param 9 (DRY_WET) on pure dynamics/EQ insertion types that don't use it.
    if !matches!(ins_t, 0 | 21 | 22 | 23 | 24) {
        msgs.push(tmp.set_perf_fx_wide(0x4A, ins_dw));
    }
    msgs.push(tmp.set_perf_fx(0x61, ins_to_rev));
    msgs.push(tmp.set_perf_fx(0x62, ins_to_var));
    msgs.push(tmp.set_perf_fx(0x63, ins_lvl));
    msgs
}

/// Loads `state` into `dev` and triggers authentic YSS236 ROM default sub-parameters for every
/// active Reverb, Variation, and Insertion FX algorithm, preserving exact levels, sends, and
/// Insertion dry/wet balance.
pub fn load_state_with_fx_defaults(dev: &mut FsvrDevice, state: &Fs1rState) {
    let cleared = state_with_zeroed_fx_types(state);
    dev.set_state(&cleared);
    for msg in fx_sync_sysex(state) {
        dev.send_midi(&msg);
    }
}

/// Sends Reverb, Variation, and Insertion type `SysEx` parameter changes after `set_state`.
/// Prefer [`load_state_with_fx_defaults`] when loading a fresh `Fs1rState` so `Effects::sync`
/// observes type transitions from 0 and populates full YSS236 ROM defaults.
pub fn sync_fx_type_defaults(dev: &mut FsvrDevice, state: &Fs1rState) {
    load_state_with_fx_defaults(dev, state);
}
