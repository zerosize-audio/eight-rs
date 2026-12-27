// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `FX` tab: Reverb (17 types), Variation (29 types), Insertion (41 types), live FSVR
//! 3-Band Master EQ response plot (`Device::effect_filter`), and Master EQ controls.

use std::sync::atomic::Ordering;

use eight_core::FsvrDevice;
use eight_core::sysex::{INSERTION_TYPES, REVERB_TYPES, VARIATION_TYPES};
use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{Pos2, Rect, Ui, vec2};
use zerosize_ui::{Capsule, DotGraph, KnobSize, Label, Switch, rule};

use super::{EditorUi, KnobSpec, at, byte_knob, enum_stepper};

const EQ_SHAPES: [&str; 2] = ["SHELF", "PEAK"];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect, setter: Option<&ParamSetter<'_>>) {
    let x0 = content.left();
    let y0 = content.top();

    // ---- Top Row: FX Rack Active Toggle + Live 3-Band Master EQ Response Plot ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(260.0, 148.0)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            ui.add(Label::section("EFFECTS RACK"));
            let mut active = !ed.shared.fx_bypass.load(Ordering::Relaxed);
            let prev = active;
            let lbl = if active { "FX ACTIVE" } else { "FX BYPASSED" };
            ui.add(Capsule::new(&mut active, lbl));
            if active != prev {
                ed.set_fx_bypass(setter, !active);
            }
            zerosize_ui::note(ui, "YSS236 HOST · REVERB + VAR + INS + 3-BAND EQ");
        },
    );

    // Live Master 3-Band EQ magnitude response queried directly from FSVR's `effect_filter`
    let eq_pts = compute_master_eq_curve(ed);
    at(
        ui,
        Rect::from_min_size(
            Pos2::new(x0 + 280.0, y0),
            vec2(content.width() - 280.0, 148.0),
        ),
        |ui| {
            ui.add(
                DotGraph::new(&eq_pts)
                    .size(content.width() - 280.0, 114.0)
                    .rows(3)
                    .axis(&[(0.0, "32 HZ"), (0.33, "250"), (0.66, "2K"), (1.0, "16K")]),
            );
        },
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 156.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- Middle Section: 3 Effect Blocks Side-by-Side (REVERB | VARIATION | INSERTION) ----
    let col3 = (content.width() - 48.0) / 3.0;
    let fmt_bi = |x: i32| format!("{:+}", x - 64);

    // Helper for a single FX byte/wide small knob so the 3 effect columns stay concise and DRY.
    let draw_fx_knob = |ed: &mut EditorUi,
                        ui: &mut Ui,
                        idx: usize,
                        wide_base: Option<usize>,
                        label: &str,
                        signed: bool,
                        salt: &'static str| {
        let mut val = ed.patch.perf_fx(idx);
        let stored = ed.reference.perf_fx(idx);
        let spec = KnobSpec {
            min: i32::from(signed),
            max: 127,
            size: KnobSize::Small,
            label,
            signed,
            fmt: signed.then_some(&fmt_bi as &dyn Fn(i32) -> String),
        };
        if byte_knob(ui, &mut val, stored, &spec, salt) {
            let syx = match wide_base {
                // The knob is the low seven bits. Keep the high ones, which some types use.
                Some(base) => {
                    let high = ed.patch.perf_fx_wide(base) & !0x7F;
                    ed.patch.set_perf_fx_wide(base, high | u16::from(val))
                }
                None => ed.patch.set_perf_fx(idx, val),
            };
            ed.send_sysex_and_persist(&syx);
        }
    };

    // 1. REVERB (fx[0x58]=type, 0x59=pan, 0x5A=return, 0x00/0x02/0x04/0x06=wide params 1..4)
    let c0x = x0;
    at(
        ui,
        Rect::from_min_size(Pos2::new(c0x, y0 + 174.0), vec2(col3, 254.0)),
        |ui| {
            ui.add(Label::section("REVERB"));
            ui.add_space(6.0);
            let mut rtype = usize::from(ed.patch.perf_fx(0x58)).min(REVERB_TYPES.len() - 1);
            let st_rt = usize::from(ed.reference.perf_fx(0x58)).min(REVERB_TYPES.len() - 1);
            if enum_stepper(
                ui,
                "revtype",
                "REVERB TYPE",
                &mut rtype,
                st_rt,
                &REVERB_TYPES,
                col3 - 10.0,
            ) {
                ed.set_fx_type(0x58, rtype as u8);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                draw_fx_knob(ed, ui, 0x5A, None, "RETURN", false, "revret");
                draw_fx_knob(ed, ui, 0x59, None, "PAN", true, "revpan");
                draw_fx_knob(ed, ui, 0x01, Some(0x00), "TIME", false, "revp1");
                draw_fx_knob(ed, ui, 0x03, Some(0x02), "DIFF", false, "revp2");
            });
        },
    );

    // 2. VARIATION (fx[0x5B]=type, 0x5C=pan, 0x5D=return, 0x5E=var->rev, 0x18/0x1A=params 1..2)
    let c1x = x0 + col3 + 24.0;
    at(
        ui,
        Rect::from_min_size(Pos2::new(c1x, y0 + 174.0), vec2(col3, 254.0)),
        |ui| {
            ui.add(Label::section("VARIATION"));
            ui.add_space(6.0);
            let mut vtype = usize::from(ed.patch.perf_fx(0x5B)).min(VARIATION_TYPES.len() - 1);
            let st_vt = usize::from(ed.reference.perf_fx(0x5B)).min(VARIATION_TYPES.len() - 1);
            if enum_stepper(
                ui,
                "vartype",
                "VARIATION TYPE",
                &mut vtype,
                st_vt,
                &VARIATION_TYPES,
                col3 - 10.0,
            ) {
                ed.set_fx_type(0x5B, vtype as u8);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                draw_fx_knob(ed, ui, 0x5D, None, "RETURN", false, "varret");
                draw_fx_knob(ed, ui, 0x5C, None, "PAN", true, "varpan");
                draw_fx_knob(ed, ui, 0x5E, None, "TO REV", false, "var2rev");
                draw_fx_knob(ed, ui, 0x19, Some(0x18), "PAR 1", false, "varp1");
            });
        },
    );

    // 3. INSERTION (fx[0x5F]=type, 0x60=pan, 0x61=to_rev, 0x62=to_var, 0x63=level)
    let c2x = x0 + (col3 + 24.0) * 2.0;
    at(
        ui,
        Rect::from_min_size(Pos2::new(c2x, y0 + 174.0), vec2(col3, 254.0)),
        |ui| {
            ui.add(Label::section("INSERTION"));
            ui.add_space(6.0);
            let mut itype = usize::from(ed.patch.perf_fx(0x5F)).min(INSERTION_TYPES.len() - 1);
            let st_it = usize::from(ed.reference.perf_fx(0x5F)).min(INSERTION_TYPES.len() - 1);
            if enum_stepper(
                ui,
                "instype",
                "INSERTION TYPE",
                &mut itype,
                st_it,
                &INSERTION_TYPES,
                col3 - 10.0,
            ) {
                ed.set_fx_type(0x5F, itype as u8);
            }
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                draw_fx_knob(ed, ui, 0x63, None, "LEVEL", false, "inslvl");
                draw_fx_knob(ed, ui, 0x60, None, "PAN", true, "inspan");
                draw_fx_knob(ed, ui, 0x61, None, "TO REV", false, "ins2rev");
                draw_fx_knob(ed, ui, 0x62, None, "TO VAR", false, "ins2var");
            });
        },
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 436.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- Bottom Row: 3-Band Master Parametric EQ ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 454.0), vec2(content.width(), 38.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                ui.add(Label::section("3-BAND MASTER EQ"));
                let mut lo_shape = usize::from(ed.patch.perf_fx(0x67) & 1);
                let prev_lo_shape = lo_shape;
                ui.add(Label::caption("LOW"));
                ui.add(Switch::new(&mut lo_shape, &EQ_SHAPES).size(136.0, 28.0));
                if lo_shape != prev_lo_shape {
                    let syx = ed.patch.set_perf_fx(0x67, lo_shape as u8);
                    ed.send_sysex_and_persist(&syx);
                }
                let mut hi_shape = usize::from(ed.patch.perf_fx(0x6E) & 1);
                let prev_hi_shape = hi_shape;
                ui.add(Label::caption("HIGH"));
                ui.add(Switch::new(&mut hi_shape, &EQ_SHAPES).size(136.0, 28.0));
                if hi_shape != prev_hi_shape {
                    let syx = ed.patch.set_perf_fx(0x6E, hi_shape as u8);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    let eq_knobs: [(usize, &str, i32, i32, bool); 9] = [
        (0x64, "LO GAIN", 52, 76, true),
        (0x65, "LO FREQ", 4, 40, false),
        (0x66, "LO Q", 1, 120, false),
        (0x68, "MID GN", 52, 76, true),
        (0x69, "MID FRQ", 14, 54, false),
        (0x6A, "MID Q", 1, 120, false),
        (0x6B, "HI GAIN", 52, 76, true),
        (0x6C, "HI FREQ", 28, 58, false),
        (0x6D, "HI Q", 1, 120, false),
    ];
    let col9 = content.width() / 9.0;
    for (i, (idx, lbl, lo, hi, signed)) in eq_knobs.into_iter().enumerate() {
        let mut v = ed.patch.perf_fx(idx);
        let st = ed.reference.perf_fx(idx);
        let fmt_db = |x: i32| format!("{:+}dB", x - 64);
        let fmt: Option<&dyn Fn(i32) -> String> = if signed { Some(&fmt_db) } else { None };
        let cx = x0 + col9 * (i as f32) + (col9 - 76.0) * 0.5;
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
            Rect::from_min_size(Pos2::new(cx, y0 + 506.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("eq", idx)) {
                    let syx = ed.patch.set_perf_fx(idx, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }
}

fn compute_master_eq_curve(ed: &EditorUi) -> Vec<[f32; 2]> {
    let n = 64usize;
    let hz: Vec<f64> = (0..=n)
        .map(|i| 32.0 * (500.0_f64).powf(i as f64 / n as f64))
        .collect();
    let common = ed.patch.perf_common_and_fx();
    // Sum the 3 Master EQ bands using FSVR's real DSP `effectFilter` (bytes 180, 184, 187 in perf common+fx)
    let mut sum_db = vec![0.0f64; hz.len()];
    let mut any = false;
    for at_byte in [80 + 0x64, 80 + 0x68, 80 + 0x6B] {
        if let Some(band) = FsvrDevice::effect_filter(common, at_byte, false, &hz) {
            for (acc, &d) in sum_db.iter_mut().zip(band.iter()) {
                *acc += d;
            }
            any = true;
        }
    }
    if !any {
        return (0..=n).map(|i| [i as f32 / n as f32, 0.5]).collect();
    }
    sum_db
        .iter()
        .enumerate()
        .map(|(i, &db)| {
            let x = i as f32 / n as f32;
            let y = ((db as f32 + 15.0) / 30.0).clamp(0.04, 0.96);
            [x, y]
        })
        .collect()
}
