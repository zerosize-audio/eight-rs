// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Mandatory `HOME` page: Patch hero, scoped randomizer + undo, interactive FS1R signal flow,
//! and 8 DAW-automatable Master Performance Encoders (`E1–E8`).

use eight_core::Fs1rState;
use eight_core::sysex::{CATEGORIES, FILTER_TYPES, REVERB_TYPES};
use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{Pos2, Rect, Ui, vec2};
use zerosize_ui::{
    AmountSlider, Button, Icon, KnobSize, Label, Node, NodeLayout, NodeState, Segment, Step, entry,
    patch_stepper, rule, signal_chain,
};

use super::{EditorUi, Page, at, daw_knob, next_rand};
use crate::value_entry;

const SCOPES: [&str; 4] = ["ALL", "OPS", "FILTER", "FX"];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect, setter: Option<&ParamSetter<'_>>) {
    let x0 = content.left();
    let y0 = content.top();

    // ---- Top-Left: Bank Caption & Huge Patch Stepper ----
    let rom_ok = ed
        .shared
        .rom_loaded
        .load(std::sync::atomic::Ordering::Relaxed);
    let bank_caption = if rom_ok {
        "BYO EPROM · PERFORMANCE"
    } else {
        "ALGORITHMIC INIT · 8-OP FM + FORMANT"
    };
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0 + 130.0, y0 + 8.0), vec2(360.0, 22.0)),
        |ui| {
            ui.add(Label::caption(bank_caption));
        },
    );
    let num_str = format!("{:03}", ed.selected_prog + 1);
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0 - 14.0, y0 + 28.0), vec2(490.0, 118.0)),
        |ui| {
            if let Some(step) = patch_stepper(ui, &num_str, 110.0) {
                let max_n = if rom_ok {
                    384usize
                } else {
                    Fs1rState::INIT_TEMPLATE_COUNT
                };
                let next = match step {
                    Step::Prev => {
                        if ed.selected_prog == 0 {
                            max_n - 1
                        } else {
                            ed.selected_prog - 1
                        }
                    }
                    Step::Next => (ed.selected_prog + 1) % max_n,
                };
                if rom_ok {
                    ed.selected_prog = next;
                    ed.shared
                        .push_cmd(crate::engine::EngineCmd::LoadRomPerf(next as i32));
                } else {
                    ed.load_template(next);
                }
            }
        },
    );

    // ---- Top-Right: Patch Title, Category/Modified Sub-line, Scoped Randomizer ----
    let perf_name = ed.patch.perf_name();
    let cat_idx = (ed.patch.voice(0, 0x0E) as usize).min(CATEGORIES.len() - 1);
    let alg = usize::from(ed.patch.voice(0, 0x2C)) + 1;
    let modified = ed.patch != ed.reference;
    let sub_line = format!(
        "{} · ALG {:02} · {}",
        CATEGORIES[cat_idx],
        alg,
        if modified { "MODIFIED" } else { "SAVED" }
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(560.0, y0 + 14.0), vec2(660.0, 210.0)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            ui.add(Label::title(if perf_name.is_empty() {
                "INIT PERF"
            } else {
                &perf_name
            }));
            ui.add(Label::sub(&sub_line).style(zerosize_ui::Type::SUBLABEL));

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                // AmountSlider with universal typed `%` entry + before_press + Alt-click reset
                let mut pct = (ed.rand_amount * 100.0).round() as i32;
                let s_resp = ui.add(AmountSlider::new(&mut ed.rand_amount));
                if let Some(prev) = value_entry::before_press(ui, &s_resp, pct) {
                    ed.rand_amount = (prev as f32) / 100.0;
                    pct = prev;
                }
                let alt = ui.input(|i| i.modifiers.alt);
                let amt_key = ui.id().with("home-rand-amount");
                if s_resp.clicked() && alt {
                    ed.rand_amount = 0.30;
                } else if s_resp.double_clicked() && !alt {
                    entry::open(ui.ctx(), amt_key, format!("{pct}%"));
                }
                if let Some(v) = entry::show(ui, amt_key, s_resp.rect, &|t| {
                    value_entry::read_with_units(t, 0, 100, &|x| format!("{x}%"))
                }) {
                    ed.rand_amount = (v.clamp(0, 100) as f32) / 100.0;
                }

                if ui
                    .add(
                        Button::new("RANDOM")
                            .strong(true)
                            .icon(Icon::Dice)
                            .width(146.0),
                    )
                    .clicked()
                {
                    randomize_patch(ed);
                }
                if ui
                    .add_enabled(!ed.undo_stack.is_empty(), Button::new("UNDO"))
                    .clicked()
                {
                    ed.undo();
                }
            });

            ui.add(Segment::new(&mut ed.rand_scope, &SCOPES).caption("SCOPE"));
        },
    );

    // ---- Middle Row: Interactive FS1R Signal Flow (Parts on Left -> Engine Chain on Right) ----
    let part_states: [(String, String, NodeState); 4] = std::array::from_fn(|p| {
        let active = ed.patch.part(p, 0x04) != 0x7F && ed.patch.part(p, 0x01) != 0;
        let vname = ed.patch.voice_name(p);
        let alg_n = usize::from(ed.patch.voice(p, 0x2C)) + 1;
        let detail = if active {
            format!("ALG {alg_n:02} · {}", vname.trim())
        } else {
            "OFF".to_owned()
        };
        let st = if active {
            NodeState::On
        } else {
            NodeState::Off
        };
        (format!("PART {}", p + 1), detail, st)
    });

    for (i, (title, detail, st)) in part_states.iter().enumerate() {
        let px = x0 + 10.0 + 250.0 * (i % 2) as f32;
        let py = y0 + 256.0 + 82.0 * (i / 2) as f32;
        at(
            ui,
            Rect::from_min_size(Pos2::new(px, py), vec2(236.0, 62.0)),
            |ui| {
                if ui.add(Node::new(title).detail(detail).state(*st)).clicked() {
                    ed.active_part = i;
                    ed.page = Page::Parts as usize;
                }
            },
        );
    }

    let p0 = ed.active_part;
    let alg_txt = format!(
        "ALG {:02} · FB {}",
        ed.patch.voice(p0, 0x2C) + 1,
        ed.patch.voice(p0, 0x3D)
    );
    let unv_on = (0..8).any(|o| ed.patch.op(p0, o, 35 + 11) > 0);
    let fseq_detail = if ed.telemetry.fseq_frames > 0 {
        format!("{} FRM", ed.telemetry.fseq_frames)
    } else if unv_on {
        "UNV ACTIVE".to_owned()
    } else {
        "STANDBY".to_owned()
    };
    let flt_on = ed.patch.part(p0, 0x07) != 0;
    let flt_type = FILTER_TYPES
        .get(ed.patch.voice(p0, 0x54) as usize)
        .copied()
        .unwrap_or("LPF 24");
    let flt_detail = format!("{flt_type} · {}", ed.patch.voice(p0, 0x57));
    let fx_bypass = ed
        .shared
        .fx_bypass
        .load(std::sync::atomic::Ordering::Relaxed);
    let rev_name = REVERB_TYPES
        .get(ed.patch.perf_fx(0x58) as usize)
        .copied()
        .unwrap_or("OFF");

    at(
        ui,
        Rect::from_min_max(
            Pos2::new(556.0, y0 + 278.0),
            Pos2::new(content.right(), y0 + 404.0),
        ),
        |ui| {
            let chain = [
                Node::new("8-OP FM")
                    .detail(&alg_txt)
                    .state(NodeState::On)
                    .layout(NodeLayout::Column),
                Node::new("FORMANT")
                    .detail(&fseq_detail)
                    .state(if unv_on || ed.telemetry.fseq_frames > 0 {
                        NodeState::On
                    } else {
                        NodeState::Off
                    })
                    .layout(NodeLayout::Column),
                Node::new("FILTER")
                    .detail(&flt_detail)
                    .state(if flt_on {
                        NodeState::On
                    } else {
                        NodeState::Bypass
                    })
                    .layout(NodeLayout::Column),
                Node::new("FX RACK")
                    .detail(if fx_bypass { "BYPASS" } else { rev_name })
                    .state(if fx_bypass {
                        NodeState::Bypass
                    } else {
                        NodeState::On
                    })
                    .layout(NodeLayout::Column),
                Node::new("OUT")
                    .detail("STEREO")
                    .state(NodeState::On)
                    .layout(NodeLayout::Column),
            ];
            if let Some(hit) = signal_chain(ui, &chain) {
                ed.page = match hit {
                    0 => Page::Ops as usize,
                    1 => Page::Formant as usize,
                    2 => Page::Filter as usize,
                    3 => Page::Fx as usize,
                    _ => Page::Analyzer as usize,
                };
            }
        },
    );

    // ---- Divider Rule ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 436.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- Bottom Row: 8 Large DAW-Automatable Master Performance Encoders (E1..E8) ----
    let enc_defs: [(&str, &str, &nih_plug::prelude::IntParam, u8); 8] = [
        ("E1", "KNOB 1", &ed.params.knob1, 16),
        ("E2", "KNOB 2", &ed.params.knob2, 17),
        ("E3", "KNOB 3", &ed.params.knob3, 18),
        ("E4", "KNOB 4", &ed.params.knob4, 19),
        ("E5", "CUTOFF", &ed.params.cutoff, 74),
        ("E6", "RESO", &ed.params.reso, 71),
        ("E7", "FORMANT", &ed.params.formant, 14),
        ("E8", "FM DEPTH", &ed.params.fm_depth, 15),
    ];

    let col_w = content.width() / 8.0;
    for (i, (slot, label, param, cc)) in enc_defs.into_iter().enumerate() {
        let cx = x0 + col_w * (i as f32) + (col_w - 112.0) * 0.5;
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 480.0), vec2(124.0, 186.0)),
            |ui| {
                if let Some(val) = daw_knob(ui, param, setter, slot, label, KnobSize::Large) {
                    ed.shared
                        .push_cmd(crate::engine::EngineCmd::Midi(vec![0xB0, cc, val as u8]));
                }
            },
        );
    }
}

fn randomize_patch(ed: &mut EditorUi) {
    ed.push_undo();
    let amt = ed.rand_amount.clamp(0.05, 1.0);
    let p = ed.active_part;
    let scope = ed.rand_scope; // 0=ALL, 1=OPS, 2=FILTER, 3=FX

    let jitter = |cur: u8, lo: i32, hi: i32, seed: &mut u64| -> u8 {
        let span = ((hi - lo) as f32 * amt).max(1.0);
        let r = ((next_rand(seed) % 2001) as f32 / 1000.0) - 1.0; // -1..+1
        (i32::from(cur) + (r * span).round() as i32).clamp(lo, hi) as u8
    };

    if scope == 0 || scope == 1 {
        if amt > 0.45 {
            let alg = (next_rand(&mut ed.rand_seed) % 88) as u8;
            ed.patch.set_voice(p, 0x2C, alg);
        }
        let fb = jitter(ed.patch.voice(p, 0x3D), 0, 7, &mut ed.rand_seed);
        ed.patch.set_voice(p, 0x3D, fb);
        for op in 0..8 {
            let form = jitter(ed.patch.op_bits(p, op, 4, 0, 3), 0, 7, &mut ed.rand_seed);
            ed.patch.set_op_bits(p, op, 4, 0, 3, form);
            let coarse = jitter(ed.patch.op(p, op, 1), 1, 14, &mut ed.rand_seed);
            ed.patch.set_op(p, op, 1, coarse);
            let det = jitter(ed.patch.op(p, op, 7), 8, 22, &mut ed.rand_seed);
            ed.patch.set_op(p, op, 7, det);
            let cur_lvl = ed.patch.op(p, op, 22);
            if cur_lvl > 0 || amt > 0.6 {
                let lvl = jitter(cur_lvl.max(40), 35, 99, &mut ed.rand_seed);
                ed.patch.set_op(p, op, 22, lvl);
            }
            let dec = jitter(ed.patch.op(p, op, 17), 18, 75, &mut ed.rand_seed);
            ed.patch.set_op(p, op, 17, dec);
        }
    }

    if scope == 0 || scope == 2 {
        ed.patch.set_part(p, 0x07, 1);
        let cut = jitter(ed.patch.voice(p, 0x57), 32, 127, &mut ed.rand_seed);
        ed.patch.set_voice(p, 0x57, cut);
        let res = jitter(ed.patch.voice(p, 0x55), 16, 92, &mut ed.rand_seed);
        ed.patch.set_voice(p, 0x55, res);
        let feg = jitter(ed.patch.voice(p, 0x64), 32, 108, &mut ed.rand_seed);
        ed.patch.set_voice(p, 0x64, feg);
    }

    if scope == 0 || scope == 3 {
        let rev = (next_rand(&mut ed.rand_seed) % 12) as u8;
        ed.patch.set_perf_fx(0x58, rev);
        let rret = jitter(ed.patch.perf_fx(0x5A), 18, 72, &mut ed.rand_seed);
        ed.patch.set_perf_fx(0x5A, rret);
        let var = (next_rand(&mut ed.rand_seed) % 12) as u8;
        ed.patch.set_perf_fx(0x5B, var);
        let vret = jitter(ed.patch.perf_fx(0x5D), 0, 64, &mut ed.rand_seed);
        ed.patch.set_perf_fx(0x5D, vret);
    }

    ed.persist_and_push_full();
}
