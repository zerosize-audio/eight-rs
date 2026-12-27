// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `FORMANT` tab: 8 Unvoiced Formant Operators (UNV 1..8) + Live 8-Track Formant Sequence
//! (Fseq) spectrum & playback head visualizer and full Fseq parameter controls.

use eight_core::Fs1rState;
use eight_core::sysex::UNV_MODES;
use nih_plug_egui::egui::{Align2, CornerRadius, Pos2, Rect, Stroke, StrokeKind, Ui, pos2, vec2};
use zerosize_ui::{Capsule, KnobSize, Label, Segment, Skin, Switch, Type, paint_tracked, rule};

use super::{EditorUi, KnobSpec, at, byte_knob};

const PART_TABS: [&str; 4] = ["P1", "P2", "P3", "P4"];
const UNV_TABS: [&str; 8] = ["U1", "U2", "U3", "U4", "U5", "U6", "U7", "U8"];
const FSEQ_PARTS: [&str; 5] = ["OFF", "P1", "P2", "P3", "P4"];
const LOOP_MODES: [&str; 2] = ["ONE-SHOT", "LOOP"];
const PLAY_MODES: [&str; 2] = ["SCRATCH", "FSEQ"];
const PITCH_MODES: [&str; 2] = ["PITCH", "NON-PITCH"];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    let x0 = content.left();
    let y0 = content.top();
    let p = ed.active_part;
    let u = ed.active_unv;

    // ---- Top Bar: Part, Unvoiced Operator 1..8, Fseq Part Assignment ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(content.width(), 44.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                ui.add(Segment::new(&mut ed.active_part, &PART_TABS).caption("PART"));
                ui.add(Segment::new(&mut ed.active_unv, &UNV_TABS).caption("UNVOICED"));

                let mut fpart = usize::from(ed.patch.perf_c(0x15)).min(4);
                let prev_fp = fpart;
                ui.add(Segment::new(&mut fpart, &FSEQ_PARTS).caption("FSEQ PART"));
                if fpart != prev_fp {
                    let syx = ed.patch.set_perf_c(0x15, fpart as u8);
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

    // ---- Upper Canvas: Live 8-Track Formant Sequence (Fseq) Spectrum & Playhead ----
    let vis_rect = Rect::from_min_size(Pos2::new(x0, y0 + 68.0), vec2(content.width(), 196.0));
    draw_fseq_visualizer(ed, ui, vis_rect, p);

    // ---- Middle Row: Formant Sequence Playback Controls ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 278.0), vec2(content.width(), 42.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                ui.add(Label::section("FSEQ TRANSPORT"));

                let mut lmode = usize::from(ed.patch.perf_c(0x20) & 1);
                let prev_lm = lmode;
                ui.add(Switch::new(&mut lmode, &LOOP_MODES).size(168.0, 30.0));
                if lmode != prev_lm {
                    let syx = ed.patch.set_perf_c(0x20, lmode as u8);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut play_mode = usize::from(ed.patch.perf_c(0x21).saturating_sub(1).min(1));
                let prev_play_mode = play_mode;
                ui.add(Switch::new(&mut play_mode, &PLAY_MODES).size(156.0, 30.0));
                if play_mode != prev_play_mode {
                    let syx = ed.patch.set_perf_c(0x21, (play_mode + 1) as u8);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut pitch_mode = usize::from(ed.patch.perf_c(0x23) & 1);
                let prev_pitch_mode = pitch_mode;
                ui.add(Switch::new(&mut pitch_mode, &PITCH_MODES).size(216.0, 30.0));
                if pitch_mode != prev_pitch_mode {
                    let syx = ed.patch.set_perf_c(0x23, pitch_mode as u8);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut ktrig = ed.patch.perf_c(0x24) != 0;
                let prev_kt = ktrig;
                ui.add(Capsule::new(&mut ktrig, "KEY TRIG"));
                if ktrig != prev_kt {
                    let syx = ed.patch.set_perf_c(0x24, u8::from(ktrig));
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    // Fseq Knobs (6 Small Knobs across top-middle)
    let col6 = content.width() / 6.0;
    let fseq_num_row: [(usize, &str, i32, i32, bool); 6] = [
        (0x17, "FSEQ #", 0, 89, false),
        (0x18, "SPEED %", 10, 5000, true),
        (0x1A, "START", 0, 511, true),
        (0x1C, "LOOP ST", 0, 511, true),
        (0x1E, "LOOP EN", 0, 511, true),
        (0x26, "DELAY", 0, 99, false),
    ];
    for (i, (idx, lbl, lo, hi, is_wide)) in fseq_num_row.into_iter().enumerate() {
        let cx = x0 + col6 * (i as f32) + (col6 - 76.0) * 0.5;
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 324.0), vec2(84.0, 114.0)),
            |ui| {
                let mut val = if is_wide {
                    i32::from(ed.patch.perf_c_wide(idx))
                } else {
                    i32::from(ed.patch.perf_c(idx))
                }
                .clamp(lo, hi);
                let st = if is_wide {
                    i32::from(ed.reference.perf_c_wide(idx))
                } else {
                    i32::from(ed.reference.perf_c(idx))
                }
                .clamp(lo, hi);
                let resp = ui.add(
                    zerosize_ui::Knob::new(&mut val, lo..=hi)
                        .size(KnobSize::Small)
                        .style(super::PLUGIN_KNOB_STYLE)
                        .label(lbl)
                        .stored(st)
                        .default(st)
                        .id_salt(("fseqk", idx)),
                );
                let rom_ok = ed
                    .shared
                    .rom_loaded
                    .load(std::sync::atomic::Ordering::Relaxed);
                if resp.changed() && idx == 0x17 && rom_ok {
                    ed.pick_rom_fseq(val as usize + 1);
                } else if resp.changed() {
                    let syx = if is_wide {
                        ed.patch.set_perf_c_wide(idx, val as u16)
                    } else {
                        ed.patch.set_perf_c(idx, val as u8)
                    };
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 444.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- Bottom Half: Unvoiced Operator (UNV 1..8) Full Editor ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 462.0), vec2(content.width(), 38.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                ui.add(Label::section(&format!("UNVOICED OPERATOR {}", u + 1)));

                let mut umode = usize::from(ed.patch.op_bits(p, u, 36, 5, 2)).min(2);
                let prev_um = umode;
                ui.add(Switch::new(&mut umode, &UNV_MODES).size(240.0, 30.0));
                if umode != prev_um {
                    let syx = ed.patch.set_op_bits(p, u, 36, 5, 2, umode as u8);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    // 10 Unvoiced Operator Knobs across bottom row (Pitch, Formant BW/Skirt/Reso, Level, Amp EG)
    let unv_knobs: [(usize, &str, i32, i32, bool, u8, u8); 10] = [
        (36, "COARSE", 0, 31, false, 0, 5),
        (37, "FINE", 0, 127, false, 0, 7),
        (35, "TRANS", 0, 48, true, 0, 7),
        (39, "BAND W", 0, 99, false, 0, 7),
        (41, "SKIRT", 0, 7, false, 0, 3),
        (41, "RESO", 0, 7, false, 3, 3),
        (46, "LEVEL", 0, 99, false, 0, 7),
        (52, "ATK T1", 0, 99, false, 0, 7),
        (53, "DEC T2", 0, 99, false, 0, 7),
        (55, "REL T4", 0, 99, false, 0, 7),
    ];
    let col10 = content.width() / 10.0;
    for (i, (idx, lbl, lo, hi, signed, sh, wd)) in unv_knobs.into_iter().enumerate() {
        let mut v = ed.patch.op_bits(p, u, idx, sh, wd);
        let st = ed.reference.op_bits(p, u, idx, sh, wd);
        let fmt_tr = |x: i32| format!("{:+}", x - 24);
        let fmt: Option<&dyn Fn(i32) -> String> = if signed { Some(&fmt_tr) } else { None };
        let cx = x0 + col10 * (i as f32) + (col10 - 74.0) * 0.5;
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
            Rect::from_min_size(Pos2::new(cx, y0 + 514.0), vec2(80.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut v, st, &spec, ("unv", p, u, idx, sh)) {
                    let syx = ed.patch.set_op_bits(p, u, idx, sh, wd, v);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }
}

fn draw_fseq_visualizer(ed: &EditorUi, ui: &mut Ui, rect: Rect, part: usize) {
    let skin = Skin::current(ui.ctx());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(4), skin.well());
    p.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, skin.line()),
        StrokeKind::Inside,
    );

    let frames = ed.patch.fseq_frames();
    let title = if frames.is_empty() {
        "FORMANT SPECTRUM · UNVOICED 8-BAND FORMANT OVERVIEW (LOAD EPROM OR .SYX FOR FSEQ)"
            .to_owned()
    } else {
        format!(
            "FSEQ: {} · {} FRAMES · POS {}",
            ed.patch.fseq_name(),
            frames.len(),
            ed.telemetry.fseq_pos
        )
    };
    paint_tracked(
        p,
        pos2(rect.left() + 14.0, rect.top() + 16.0),
        Align2::LEFT_CENTER,
        &title,
        Type::CAPTION,
        skin.ink_2(),
    );

    let plot = Rect::from_min_max(
        pos2(rect.left() + 18.0, rect.top() + 34.0),
        pos2(rect.right() - 18.0, rect.bottom() - 18.0),
    );

    if frames.is_empty() {
        // Draw 8 live Unvoiced Formant Band bars (frequency position vs level & bandwidth)
        let col_w = plot.width() / 8.0;
        for o in 0..8 {
            let lvl = f32::from(ed.patch.op(part, o, 46)) / 99.0;
            let bw = f32::from(ed.patch.op(part, o, 39)) / 99.0;
            let live_db = ed.telemetry.op_levels[part][1][o];
            let live_t = ((live_db + 60.0) / 60.0).clamp(0.0, 1.0);
            let bx = plot.left() + col_w * (o as f32) + 12.0;
            let w = (col_w - 24.0).max(12.0);
            let h = plot.height() * (0.06 + lvl * 0.88);
            let bar = Rect::from_min_max(pos2(bx, plot.bottom() - h), pos2(bx + w, plot.bottom()));
            let is_sel = ed.active_unv == o;
            p.rect_filled(
                bar,
                CornerRadius::same(2),
                if is_sel { skin.press() } else { skin.field() },
            );
            p.rect_stroke(
                bar,
                CornerRadius::same(2),
                Stroke::new(1.2_f32, if is_sel { skin.accent } else { skin.line_hi() }),
                StrokeKind::Inside,
            );
            if live_t > 0.02 {
                let lh = plot.height() * live_t;
                p.line_segment(
                    [
                        pos2(bx, plot.bottom() - lh),
                        pos2(bx + w, plot.bottom() - lh),
                    ],
                    Stroke::new(2.0_f32, skin.accent),
                );
            }
            paint_tracked(
                p,
                pos2(bx + w * 0.5, plot.bottom() - 12.0),
                Align2::CENTER_CENTER,
                &format!("U{} · BW{}", o + 1, (bw * 99.0).round() as i32),
                Type::SUBLABEL,
                if is_sel { skin.accent } else { skin.ink_2() },
            );
        }
    } else {
        // Draw 8-track Fseq formant trajectories across all frames + live playhead
        let n = frames.len().max(2);
        for trk in 0..8usize {
            let mut pts = Vec::with_capacity(n);
            for (s, f) in frames.iter().enumerate() {
                let x = plot.left() + plot.width() * (s as f32 / (n - 1) as f32);
                let freq_word = Fs1rState::fseq_voiced_freq(f, trk);
                let y_norm = (f32::from(freq_word) / 16383.0).clamp(0.0, 1.0);
                let y = plot.bottom() - y_norm * plot.height();
                pts.push(pos2(x, y));
            }
            let col = if trk == ed.active_unv {
                skin.accent
            } else {
                skin.ink_2()
            };
            p.add(nih_plug_egui::egui::Shape::line(
                pts,
                Stroke::new(1.2_f32, col),
            ));
        }
        let pos_t = (ed.telemetry.fseq_pos.max(0) as f32 / (n - 1) as f32).clamp(0.0, 1.0);
        let px = plot.left() + pos_t * plot.width();
        p.vline(px, plot.y_range(), Stroke::new(1.5_f32, skin.accent));
    }
}
