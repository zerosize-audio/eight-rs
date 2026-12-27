// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `OPS` tab: 8 Voiced FM Operators, interactive 88-Algorithm routing diagram, live FSVR
//! operator waveform plot, live per-operator level meters, Amp EG, Freq EG & Key Scaling.

use eight_core::sysex::{SPECTRAL_FORMS, decode_algorithm};
use nih_plug_egui::egui::{
    Align2, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};
use zerosize_ui::{
    Capsule, DotGraph, Envelope, KnobSize, Label, Segment, Skin, Switch, Type, paint_tracked, rule,
};

use super::{EditorUi, KnobSpec, at, byte_knob, enum_stepper};

const PART_TABS: [&str; 4] = ["P1", "P2", "P3", "P4"];
const OP_TABS: [&str; 8] = ["OP1", "OP2", "OP3", "OP4", "OP5", "OP6", "OP7", "OP8"];
const OSC_MODES: [&str; 2] = ["RATIO", "FIXED"];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    let x0 = content.left();
    let y0 = content.top();
    let p = ed.active_part;
    let op = ed.active_op;

    // ---- Top Bar: Part, Operator, Edit All, Algorithm, Feedback ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(content.width(), 44.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                ui.add(Segment::new(&mut ed.active_part, &PART_TABS).caption("PART"));
                ui.add(Segment::new(&mut ed.active_op, &OP_TABS).caption("VOICED"));
                ui.add(Capsule::new(&mut ed.edit_all_ops, "EDIT ALL 8"));

                ui.add_space(10.0);
                let mut alg_v = i32::from(ed.patch.voice(p, 0x2C)) + 1;
                let st_alg = i32::from(ed.reference.voice(p, 0x2C)) + 1;
                ui.add(Label::caption("ALG"));
                if ui
                    .add(
                        zerosize_ui::NumberField::new(&mut alg_v, 1..=88, ("alg", p))
                            .default(st_alg)
                            .size(66.0, 30.0),
                    )
                    .changed()
                {
                    let syx = ed.patch.set_voice(p, 0x2C, (alg_v.clamp(1, 88) - 1) as u8);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut fb_v = i32::from(ed.patch.voice(p, 0x3D));
                let st_fb = i32::from(ed.reference.voice(p, 0x3D));
                ui.add(Label::caption("FB"));
                if ui
                    .add(
                        zerosize_ui::NumberField::new(&mut fb_v, 0..=7, ("fb", p))
                            .default(st_fb)
                            .size(54.0, 30.0),
                    )
                    .changed()
                {
                    let syx = ed.patch.set_voice(p, 0x3D, fb_v.clamp(0, 7) as u8);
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

    // ---- LEFT COLUMN: Interactive 88-Algorithm Diagram + Live Operator Wave + Amp EG ----
    let left_w = 450.0;
    let alg_idx = ed.patch.voice(p, 0x2C) as usize;
    let alg_rect = Rect::from_min_size(Pos2::new(x0, y0 + 68.0), vec2(left_w, 250.0));
    draw_algorithm_diagram(ed, ui, alg_rect, alg_idx, p);

    // Live Operator Waveform Preview (from FSVR's `Device::operatorWave`)
    let wave_pts: Vec<[f32; 2]> = ed
        .telemetry
        .op_wave
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            [
                i as f32 / (ed.telemetry.op_wave.len() - 1) as f32,
                (s * 0.45 + 0.5).clamp(0.0, 1.0),
            ]
        })
        .collect();
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 334.0), vec2(left_w, 162.0)),
        |ui| {
            ui.add(Label::caption(&format!(
                "OP {} WAVEFORM (LIVE FSVR)",
                op + 1
            )));
            ui.add_space(4.0);
            ui.add(DotGraph::new(&wave_pts).size(left_w, 114.0).rows(3).axis(&[
                (0.0, "0"),
                (0.5, "2π"),
                (1.0, "4π"),
            ]));
        },
    );

    // Amp EG Visual + Key Sync / Mode switches
    let t1 = i32::from(ed.patch.op(p, op, 16)) * 127 / 99;
    let t2 = i32::from(ed.patch.op(p, op, 17)) * 127 / 99;
    let l3 = i32::from(ed.patch.op(p, op, 14)) * 127 / 99;
    let t4 = i32::from(ed.patch.op(p, op, 19)) * 127 / 99;
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 516.0), vec2(left_w, 176.0)),
        |ui| {
            ui.add(Label::caption(&format!("OP {} AMPLITUDE ENVELOPE", op + 1)));
            ui.add_space(4.0);
            ui.add(Envelope::new(t1, t2, l3, t4).size(left_w, 92.0));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let mut mode = usize::from(ed.patch.op_bits(p, op, 5, 6, 1));
                let prev_m = mode;
                ui.add(Switch::new(&mut mode, &OSC_MODES).size(150.0, 30.0));
                if mode != prev_m {
                    write_op_bits(ed, p, op, 5, 6, 1, mode as u8);
                }

                let mut ksync = ed.patch.op_bits(p, op, 0, 6, 1) != 0;
                let prev_k = ksync;
                ui.add(Capsule::new(&mut ksync, "KEY SYNC"));
                if ksync != prev_k {
                    write_op_bits(ed, p, op, 0, 6, 1, u8::from(ksync));
                }
            });
        },
    );

    // ---- RIGHT COLUMN: Complete Voiced Operator Parameter Grid ----
    let rx = x0 + left_w + 36.0;
    let rw = content.right() - rx;

    // Row 1: Spectral Form + Oscillator Tuning (Spectral Form stepper + 5 Small Knobs)
    at(
        ui,
        Rect::from_min_size(Pos2::new(rx, y0 + 68.0), vec2(210.0, 56.0)),
        |ui| {
            let mut form = usize::from(ed.patch.op_bits(p, op, 4, 0, 3));
            let st_form = usize::from(ed.reference.op_bits(p, op, 4, 0, 3));
            if enum_stepper(
                ui,
                ("opform", p, op),
                "SPECTRAL FORM",
                &mut form,
                st_form,
                &SPECTRAL_FORMS,
                200.0,
            ) {
                write_op_bits(ed, p, op, 4, 0, 3, form as u8);
            }
        },
    );

    let osc_knobs: [(usize, &str, i32, i32, bool, u8, u8); 5] = [
        (1, "COARSE", 0, 31, false, 0, 7),
        (2, "FINE", 0, 127, false, 0, 7),
        (7, "DETUNE", 0, 30, true, 0, 7),
        (5, "SKIRT", 0, 7, false, 3, 3),
        (6, "BW / RES", 0, 99, false, 0, 7),
    ];
    let kw5 = (rw - 220.0) / 5.0;
    for (i, (idx, lbl, lo, hi, signed, sh, wd)) in osc_knobs.into_iter().enumerate() {
        let mut v = ed.patch.op_bits(p, op, idx, sh, wd);
        let st = ed.reference.op_bits(p, op, idx, sh, wd);
        let fmt_det = |x: i32| format!("{:+}", x - 15);
        let fmt: Option<&dyn Fn(i32) -> String> = if idx == 7 { Some(&fmt_det) } else { None };
        let cx = rx + 220.0 + kw5 * (i as f32) + (kw5 - 76.0) * 0.5;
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
            Rect::from_min_size(Pos2::new(cx, y0 + 68.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("oposc", p, op, idx, sh)) {
                    write_op_bits(ed, p, op, idx, sh, wd, v);
                }
            },
        );
    }

    // Row 2: Level & Amp EG (7 Small Knobs: LEVEL, T1, T2, T3, T4, L1, L2)
    let row2: [(usize, &str, i32, i32); 7] = [
        (22, "OUT LVL", 0, 99),
        (16, "ATK T1", 0, 99),
        (17, "DEC T2", 0, 99),
        (18, "DEC T3", 0, 99),
        (19, "REL T4", 0, 99),
        (12, "LVL L1", 0, 99),
        (14, "SUS L3", 0, 99),
    ];
    let kw7 = rw / 7.0;
    for (i, (idx, lbl, lo, hi)) in row2.into_iter().enumerate() {
        let mut v = ed.patch.op(p, op, idx);
        let st = ed.reference.op(p, op, idx);
        let cx = rx + kw7 * (i as f32) + (kw7 - 76.0) * 0.5;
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
            Rect::from_min_size(Pos2::new(cx, y0 + 210.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("opeg", p, op, idx)) {
                    write_op_byte(ed, p, op, idx, v);
                }
            },
        );
    }

    // Row 3: Hold, L2/L4, Freq EG (7 Small Knobs)
    let row3: [(usize, &str, i32, i32, bool); 7] = [
        (20, "HOLD", 0, 99, false),
        (13, "LVL L2", 0, 99, false),
        (15, "REL L4", 0, 99, false),
        (8, "FEG INI", 0, 100, true),
        (9, "FEG ATK", 0, 100, true),
        (10, "FEG AT", 0, 99, false),
        (11, "FEG DT", 0, 99, false),
    ];
    for (i, (idx, lbl, lo, hi, signed)) in row3.into_iter().enumerate() {
        let mut v = ed.patch.op(p, op, idx);
        let st = ed.reference.op(p, op, idx);
        let fmt_50 = |x: i32| format!("{:+}", x - 50);
        let fmt: Option<&dyn Fn(i32) -> String> = if signed { Some(&fmt_50) } else { None };
        let cx = rx + kw7 * (i as f32) + (kw7 - 76.0) * 0.5;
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
            Rect::from_min_size(Pos2::new(cx, y0 + 356.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("opfeg", p, op, idx)) {
                    write_op_byte(ed, p, op, idx, v);
                }
            },
        );
    }

    // Row 4: Key Scaling, Transpose, Velocity & Mod Sensitivity (7 Small Knobs)
    let row4: [(usize, &str, i32, i32, bool, u8, u8); 7] = [
        (0, "TRANS", 0, 48, true, 0, 6),
        (23, "BRK PT", 0, 99, false, 0, 7),
        (24, "L DEPTH", 0, 99, false, 0, 7),
        (25, "R DEPTH", 0, 99, false, 0, 7),
        (33, "AMP VEL", 0, 15, true, 0, 4),
        (33, "AMS", 0, 7, false, 4, 3),
        (31, "PMS", 0, 7, false, 0, 3),
    ];
    for (i, (idx, lbl, lo, hi, signed, sh, wd)) in row4.into_iter().enumerate() {
        let mut v = ed.patch.op_bits(p, op, idx, sh, wd);
        let st = ed.reference.op_bits(p, op, idx, sh, wd);
        let fmt_tr = |x: i32| format!("{:+}", x - 24);
        let fmt_v7 = |x: i32| format!("{:+}", x - 7);
        let fmt: Option<&dyn Fn(i32) -> String> = match (idx, sh) {
            (0, 0) => Some(&fmt_tr),
            (33, 0) => Some(&fmt_v7),
            _ => None,
        };
        let cx = rx + kw7 * (i as f32) + (kw7 - 76.0) * 0.5;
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
            Rect::from_min_size(Pos2::new(cx, y0 + 504.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("opsc", p, op, idx, sh)) {
                    write_op_bits(ed, p, op, idx, sh, wd, v);
                }
            },
        );
    }
}

fn write_op_byte(ed: &mut EditorUi, part: usize, op: usize, idx: usize, val: u8) {
    if ed.edit_all_ops {
        for o in 0..8 {
            let syx = ed.patch.set_op(part, o, idx, val);
            ed.send_sysex_and_persist(&syx);
        }
    } else {
        let syx = ed.patch.set_op(part, op, idx, val);
        ed.send_sysex_and_persist(&syx);
    }
}

fn write_op_bits(
    ed: &mut EditorUi,
    part: usize,
    op: usize,
    idx: usize,
    shift: u8,
    width: u8,
    val: u8,
) {
    if ed.edit_all_ops {
        for o in 0..8 {
            let syx = ed.patch.set_op_bits(part, o, idx, shift, width, val);
            ed.send_sysex_and_persist(&syx);
        }
    } else {
        let syx = ed.patch.set_op_bits(part, op, idx, shift, width, val);
        ed.send_sysex_and_persist(&syx);
    }
}

/// Interactive 88-Algorithm carrier/modulator routing canvas with live per-operator level meters.
fn draw_algorithm_diagram(ed: &mut EditorUi, ui: &mut Ui, rect: Rect, alg_idx: usize, part: usize) {
    let skin = Skin::current(ui.ctx());
    let topo = decode_algorithm(alg_idx);

    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), skin.well());
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, skin.line()),
        StrokeKind::Inside,
    );

    paint_tracked(
        p,
        pos2(rect.left() + 12.0, rect.top() + 14.0),
        Align2::LEFT_CENTER,
        &format!("ALGORITHM {:02} / 88", alg_idx + 1),
        Type::CAPTION,
        skin.ink_2(),
    );

    // Compute topological depth from carriers (0 = carrier at bottom, higher = modulator layers above)
    let mut depth = [0usize; 8];
    for _ in 0..8 {
        for &(src, dst) in &topo.edges[..topo.edge_count] {
            if src != dst {
                depth[src as usize] = depth[src as usize].max(depth[dst as usize] + 1);
            }
        }
    }
    let max_d = depth.iter().copied().max().unwrap_or(0).max(1);

    // Arrange nodes cleanly by depth row
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); max_d + 1];
    for o in 0..8 {
        rows[depth[o]].push(o);
    }
    let mut centers = [Pos2::ZERO; 8];
    let inner = rect.shrink2(vec2(26.0, 34.0));
    for (d, ops) in rows.iter().enumerate() {
        let y = if max_d == 0 {
            inner.center().y
        } else {
            inner.bottom() - (d as f32 / max_d as f32) * (inner.height() - 18.0) - 9.0
        };
        let n = ops.len().max(1);
        for (i, &o) in ops.iter().enumerate() {
            let x = inner.left() + inner.width() * (i as f32 + 0.5) / (n as f32);
            centers[o] = pos2(x, y);
        }
    }

    // Draw modulation connection lines
    for &(src, dst) in &topo.edges[..topo.edge_count] {
        let c0 = centers[src as usize];
        let c1 = centers[dst as usize];
        if src == dst {
            let loop_r = Rect::from_min_max(
                pos2(c0.x + 14.0, c0.y - 22.0),
                pos2(c0.x + 28.0, c0.y + 4.0),
            );
            p.rect_stroke(
                loop_r,
                CornerRadius::same(2),
                Stroke::new(1.2_f32, skin.accent),
                StrokeKind::Inside,
            );
        } else {
            p.line_segment(
                [pos2(c0.x, c0.y + 15.0), pos2(c1.x, c1.y - 15.0)],
                Stroke::new(1.2_f32, skin.line_hi()),
            );
        }
    }

    // Carrier output bus line
    let bus_y = rect.bottom() - 12.0;
    p.hline(
        (inner.left() + 8.0)..=(inner.right() - 8.0),
        bus_y,
        Stroke::new(1.2_f32, skin.line_hi()),
    );

    // Draw 8 clickable operator nodes with live level bars
    for (o, &c) in centers.iter().enumerate() {
        let node_r = Rect::from_center_size(c, vec2(40.0, 28.0));
        let is_car = (topo.carriers & (1u8 << o)) != 0;
        let is_sel = ed.active_op == o;
        let lvl = ed.patch.op(part, o, 22);
        let live_db = ed.telemetry.op_levels[part][0][o];
        let live_t = ((live_db + 60.0) / 60.0).clamp(0.0, 1.0);

        if is_car {
            p.line_segment(
                [pos2(c.x, node_r.bottom()), pos2(c.x, bus_y)],
                Stroke::new(1.2_f32, skin.ink_2()),
            );
        }

        let fill = if is_sel { skin.press() } else { skin.ground };
        let stroke_col = if is_sel {
            skin.accent
        } else if is_car {
            skin.ink
        } else if lvl == 0 {
            skin.line()
        } else {
            skin.line_hi()
        };
        p.rect_filled(node_r, CornerRadius::same(3), fill);
        if live_t > 0.02 {
            let bar = Rect::from_min_max(
                pos2(node_r.left() + 2.0, node_r.bottom() - 3.0),
                pos2(
                    node_r.left() + 2.0 + (node_r.width() - 4.0) * live_t,
                    node_r.bottom() - 1.0,
                ),
            );
            p.rect_filled(bar, 0.0, skin.accent);
        }
        p.rect_stroke(
            node_r,
            CornerRadius::same(3),
            Stroke::new(if is_sel { 1.6_f32 } else { 1.0_f32 }, stroke_col),
            StrokeKind::Inside,
        );
        paint_tracked(
            p,
            pos2(c.x, c.y - 1.0),
            Align2::CENTER_CENTER,
            &format!("{}", o + 1),
            Type::SUBLABEL,
            if is_sel {
                skin.accent
            } else if lvl == 0 {
                skin.ink_off()
            } else {
                skin.ink
            },
        );

        let resp = ui.interact(node_r, ui.id().with(("alg-op", o)), Sense::click());
        if resp.clicked() {
            ed.active_op = o;
        }
    }

    if let Some(fb_op) = topo.feedback_op {
        let c = centers[fb_op as usize];
        let pts = vec![
            pos2(c.x + 18.0, c.y - 14.0),
            pos2(c.x + 25.0, c.y - 14.0),
            pos2(c.x + 25.0, c.y),
            pos2(c.x + 20.0, c.y),
        ];
        p.add(Shape::line(pts, Stroke::new(1.1_f32, skin.accent)));
    }
}
