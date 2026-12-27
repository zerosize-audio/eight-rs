// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `FILTER` tab: Voice Filter (live magnitude `DotGraph`, 6 types, Filter EG) + Dual LFOs
//! (`LFO 1` & `LFO 2`) + Pitch EG.

use eight_core::sysex::{FILTER_TYPES, LFO_WAVES, LFO2_PHASES, PEG_RANGES};
use nih_plug_egui::egui::{Pos2, Rect, Ui, vec2};
use zerosize_ui::{Capsule, DotGraph, Envelope, KnobSize, Label, Segment, Switch, rule};

use super::{EditorUi, KnobSpec, at, byte_knob, enum_stepper};

const PART_TABS: [&str; 4] = ["P1", "P2", "P3", "P4"];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    let x0 = content.left();
    let y0 = content.top();
    let p = ed.active_part;

    // ---- Top Bar: Part + Filter Switch + Filter Type Segment ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(content.width(), 44.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                ui.add(Segment::new(&mut ed.active_part, &PART_TABS).caption("PART"));

                let mut flt_on = ed.patch.part(p, 0x07) != 0;
                let prev_on = flt_on;
                ui.add(Capsule::new(&mut flt_on, "VOICE FILTER"));
                if flt_on != prev_on {
                    let syx = ed.patch.set_part(p, 0x07, u8::from(flt_on));
                    ed.send_sysex_and_persist(&syx);
                }

                let mut ftype = usize::from(ed.patch.voice(p, 0x54)).min(FILTER_TYPES.len() - 1);
                let prev_ft = ftype;
                ui.add(Segment::new(&mut ftype, &FILTER_TYPES).caption("TYPE"));
                if ftype != prev_ft {
                    let syx = ed.patch.set_voice(p, 0x54, ftype as u8);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 50.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- LEFT COLUMN: Live Filter Response Curve + Filter Knobs + Filter EG ----
    let left_w = 576.0;
    let ftype = ed.patch.voice(p, 0x54);
    let cutoff = ed.patch.voice(p, 0x57);
    let reso = ed.patch.voice(p, 0x55);
    let curve = compute_filter_curve(ftype, cutoff, reso);
    let cut_x = (f32::from(cutoff) / 127.0).clamp(0.02, 0.98);

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 68.0), vec2(left_w, 196.0)),
        |ui| {
            ui.add(
                DotGraph::new(&curve)
                    .size(left_w, 160.0)
                    .rows(4)
                    .marker(cut_x)
                    .axis(&[(0.0, "20 HZ"), (0.33, "200"), (0.66, "2K"), (1.0, "20K")]),
            );
        },
    );

    // Row 1: 6 Core Filter Knobs
    let flt_row1: [(usize, &str, i32, i32, bool); 6] = [
        (0x57, "CUTOFF", 0, 127, false),
        (0x55, "RESO", 0, 116, false),
        (0x5D, "IN GAIN", 0, 24, true),
        (0x64, "FEG DPT", 0, 127, true),
        (0x5B, "KBD DPT", 0, 127, true),
        (0x56, "RES VEL", 0, 14, true),
    ];
    let kw6 = left_w / 6.0;
    for (i, (idx, lbl, lo, hi, signed)) in flt_row1.into_iter().enumerate() {
        let mut v = ed.patch.voice(p, idx);
        let st = ed.reference.voice(p, idx);
        let fmt_g = |x: i32| format!("{:+}dB", x - 12);
        let fmt_bi = |x: i32| format!("{:+}", x - 64);
        let fmt_v7 = |x: i32| format!("{:+}", x - 7);
        let fmt: Option<&dyn Fn(i32) -> String> = match idx {
            0x5D => Some(&fmt_g),
            0x64 | 0x5B => Some(&fmt_bi),
            0x56 => Some(&fmt_v7),
            _ => None,
        };
        let cx = x0 + kw6 * (i as f32) + (kw6 - 76.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Small,
            label: lbl,
            signed,
            fmt,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 278.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("flt1", p, idx)) {
                    let syx = ed.patch.set_voice(p, idx, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    // Filter EG visual + 6 EG Knobs
    let ft1 = i32::from(ed.patch.voice(p, 0x69)) * 127 / 99;
    let ft2 = i32::from(ed.patch.voice(p, 0x6A)) * 127 / 99;
    let fl3 = i32::from(ed.patch.voice(p, 0x68)) * 127 / 100;
    let ft4 = i32::from(ed.patch.voice(p, 0x6C)) * 127 / 99;
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 408.0), vec2(left_w, 108.0)),
        |ui| {
            ui.add(Label::caption("FILTER ENVELOPE"));
            ui.add_space(4.0);
            ui.add(Envelope::new(ft1, ft2, fl3, ft4).size(left_w, 76.0));
        },
    );

    let feg_knobs: [(usize, &str, i32, i32, bool); 6] = [
        (0x69, "FEG T1", 0, 99, false),
        (0x6A, "FEG T2", 0, 99, false),
        (0x6B, "FEG T3", 0, 99, false),
        (0x6C, "FEG T4", 0, 99, false),
        (0x66, "FEG L1", 0, 100, true),
        (0x68, "FEG L3", 0, 100, true),
    ];
    for (i, (idx, lbl, lo, hi, signed)) in feg_knobs.into_iter().enumerate() {
        let mut v = ed.patch.voice(p, idx);
        let st = ed.reference.voice(p, idx);
        let fmt_50 = |x: i32| format!("{:+}", x - 50);
        let fmt: Option<&dyn Fn(i32) -> String> = if signed { Some(&fmt_50) } else { None };
        let cx = x0 + kw6 * (i as f32) + (kw6 - 76.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Small,
            label: lbl,
            signed,
            fmt,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 528.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("feg", p, idx)) {
                    let syx = ed.patch.set_voice(p, idx, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    // ---- RIGHT COLUMN: LFO 1, LFO 2 & Pitch EG ----
    let rx = x0 + left_w + 40.0;
    let rw = content.right() - rx;
    let rkw6 = rw / 6.0;

    // LFO 1 Header + Wave + Key Sync
    at(
        ui,
        Rect::from_min_size(Pos2::new(rx, y0 + 68.0), vec2(rw, 54.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let mut l1w = usize::from(ed.patch.voice(p, 0x10)).min(LFO_WAVES.len() - 1);
                let st_w = usize::from(ed.reference.voice(p, 0x10)).min(LFO_WAVES.len() - 1);
                if enum_stepper(
                    ui,
                    ("lfo1w", p),
                    "LFO 1 WAVE",
                    &mut l1w,
                    st_w,
                    &LFO_WAVES,
                    190.0,
                ) {
                    let syx = ed.patch.set_voice(p, 0x10, l1w as u8);
                    ed.send_sysex_and_persist(&syx);
                }
                let mut sync = ed.patch.voice(p, 0x13) != 0;
                let prev = sync;
                ui.add(Capsule::new(&mut sync, "LFO1 SYNC"));
                if sync != prev {
                    let syx = ed.patch.set_voice(p, 0x13, u8::from(sync));
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    let lfo1_knobs: [(usize, &str, i32, i32); 6] = [
        (0x11, "SPEED", 0, 99),
        (0x12, "DELAY", 0, 99),
        (0x15, "PMD", 0, 99),
        (0x16, "AMD", 0, 99),
        (0x17, "FMD", 0, 99),
        (0x59, "FLT DPT", 0, 99),
    ];
    for (i, (idx, lbl, lo, hi)) in lfo1_knobs.into_iter().enumerate() {
        let mut v = ed.patch.voice(p, idx);
        let st = ed.reference.voice(p, idx);
        let cx = rx + rkw6 * (i as f32) + (rkw6 - 76.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Small,
            label: lbl,
            signed: false,
            fmt: None,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 132.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("lfo1", p, idx)) {
                    let syx = ed.patch.set_voice(p, idx, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    at(
        ui,
        Rect::from_min_size(Pos2::new(rx, y0 + 258.0), vec2(rw, 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // LFO 2 Header + Wave + Phase + Key Sync + Speed & Filter Mod Depth
    at(
        ui,
        Rect::from_min_size(Pos2::new(rx, y0 + 276.0), vec2(rw, 54.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let mut l2w = usize::from(ed.patch.voice(p, 0x18)).min(LFO_WAVES.len() - 1);
                let st_w = usize::from(ed.reference.voice(p, 0x18)).min(LFO_WAVES.len() - 1);
                if enum_stepper(
                    ui,
                    ("lfo2w", p),
                    "LFO 2 WAVE",
                    &mut l2w,
                    st_w,
                    &LFO_WAVES,
                    180.0,
                ) {
                    let syx = ed.patch.set_voice(p, 0x18, l2w as u8);
                    ed.send_sysex_and_persist(&syx);
                }
                let mut ph = usize::from(ed.patch.voice(p, 0x1C)).min(3);
                let prev_ph = ph;
                ui.add(Switch::new(&mut ph, &LFO2_PHASES).size(190.0, 30.0));
                if ph != prev_ph {
                    let syx = ed.patch.set_voice(p, 0x1C, ph as u8);
                    ed.send_sysex_and_persist(&syx);
                }
                let mut sync = ed.patch.voice(p, 0x1D) != 0;
                let prev = sync;
                ui.add(Capsule::new(&mut sync, "SYNC"));
                if sync != prev {
                    let syx = ed.patch.set_voice(p, 0x1D, u8::from(sync));
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    let lfo2_knobs: [(usize, &str, i32, i32); 3] = [
        (0x19, "LFO2 SPD", 0, 127),
        (0x5A, "FLT DPT", 0, 99),
        (0x1E, "VOICE TR", 0, 48),
    ];
    for (i, (idx, lbl, lo, hi)) in lfo2_knobs.into_iter().enumerate() {
        let mut v = ed.patch.voice(p, idx);
        let st = ed.reference.voice(p, idx);
        let fmt_tr = |x: i32| format!("{:+}", x - 24);
        let fmt: Option<&dyn Fn(i32) -> String> = if idx == 0x1E { Some(&fmt_tr) } else { None };
        let cx = rx + rkw6 * (i as f32) + (rkw6 - 76.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Small,
            label: lbl,
            signed: idx == 0x1E,
            fmt,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 340.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("lfo2", p, idx)) {
                    let syx = ed.patch.set_voice(p, idx, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    at(
        ui,
        Rect::from_min_size(Pos2::new(rx, y0 + 462.0), vec2(rw, 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // Pitch EG Header + Range + 6 Knobs
    at(
        ui,
        Rect::from_min_size(Pos2::new(rx, y0 + 480.0), vec2(rw, 38.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.add(Label::section("PITCH EG"));
                let mut rng = usize::from(ed.patch.voice(p, 0x3B) & 3);
                let prev = rng;
                ui.add(Switch::new(&mut rng, &PEG_RANGES).size(356.0, 30.0));
                if rng != prev {
                    let syx = ed.patch.set_voice(p, 0x3B, rng as u8);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    let peg_knobs: [(usize, &str, i32, i32, bool); 6] = [
        (0x1F, "PEG L0", 0, 100, true),
        (0x20, "PEG L1", 0, 100, true),
        (0x22, "PEG L4", 0, 100, true),
        (0x23, "PEG T1", 0, 99, false),
        (0x24, "PEG T2", 0, 99, false),
        (0x26, "PEG T4", 0, 99, false),
    ];
    for (i, (idx, lbl, lo, hi, signed)) in peg_knobs.into_iter().enumerate() {
        let mut v = ed.patch.voice(p, idx);
        let st = ed.reference.voice(p, idx);
        let fmt_50 = |x: i32| format!("{:+}", x - 50);
        let fmt: Option<&dyn Fn(i32) -> String> = if signed { Some(&fmt_50) } else { None };
        let cx = rx + rkw6 * (i as f32) + (rkw6 - 76.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Small,
            label: lbl,
            signed,
            fmt,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 528.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("peg", p, idx)) {
                    let syx = ed.patch.set_voice(p, idx, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }
}

/// Visual magnitude curve for the 6 FS1R Voice Filter modes (`LPF24 / LPF18 / LPF12 / HPF / BPF / NOTCH`).
fn compute_filter_curve(ftype: u8, cutoff: u8, reso: u8) -> Vec<[f32; 2]> {
    let fc = 20.0 * (1000.0_f32).powf(f32::from(cutoff) / 127.0);
    let q_val = 0.707 + (f32::from(reso.saturating_sub(16)) / 100.0).powi(2) * 8.5;
    (0..=64)
        .map(|i| {
            let x_pos = i as f32 / 64.0;
            let freq = 20.0 * (1000.0_f32).powf(x_pos);
            let ratio = (freq / fc).max(1e-3);
            let r2 = ratio * ratio;
            let denom = ((1.0 - r2).powi(2) + (ratio / q_val).powi(2)).sqrt();
            let mag = match ftype {
                0 => (1.0 / denom) * (1.0 / (1.0 + r2).sqrt()),
                1 => (1.0 / denom) * (1.0 / (1.0 + ratio * 0.7).sqrt()),
                2 => 1.0 / denom,
                3 => r2 / denom,
                4 => (ratio / q_val.max(0.9)) / denom,
                _ => (1.0 - r2).abs() / denom,
            };
            let db = 20.0 * mag.max(1e-4).log10();
            let y_pos = ((db + 36.0) / 52.0).clamp(0.02, 0.98);
            [x_pos, y_pos]
        })
        .collect()
}
