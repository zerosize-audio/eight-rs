// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Mandatory `HOME` page: Patch hero, scoped randomizer + undo, interactive FS1R signal flow,
//! and 8 DAW-automatable Master Performance Encoders (`E1–E8`).

use eight_core::Fs1rState;
use eight_core::igfx_map::IGFX_SCOPES;
use eight_core::sysex::{CATEGORIES, FILTER_TYPES, REVERB_TYPES};
use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{Pos2, Rect, Ui, vec2};
use zerosize_ui::{
    KnobSize, Label, Node, NodeLayout, NodeState, Step, patch_stepper, rule, signal_chain,
};

use super::{EditorUi, Page, at, daw_knob, igfx_ui};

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
                    ed.load_rom_performance(next);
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
        Rect::from_min_size(Pos2::new(518.0, y0 + 14.0), vec2(722.0, 210.0)),
        |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            ui.add(Label::title(if perf_name.is_empty() {
                "INIT PERF"
            } else {
                &perf_name
            }));
            ui.add(Label::sub(&sub_line).style(zerosize_ui::Type::SUBLABEL));

            let actions = igfx_ui::draw_igfx_controls(
                ui,
                &mut ed.igfx,
                &IGFX_SCOPES,
                !ed.undo_stack.is_empty(),
            );
            if actions.generate {
                ed.apply_igfx();
            }
            if actions.undo {
                ed.undo();
            }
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
    let fseq_frames = ed.patch.fseq_frames().len();
    let fseq_detail = if fseq_frames > 0 {
        format!("{fseq_frames} FRM")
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
                    .state(if unv_on || fseq_frames > 0 {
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
    let enc_defs: [(&str, &str, &nih_plug::prelude::IntParam); 8] = [
        ("E1", "KNOB 1", &ed.params.knob1),
        ("E2", "KNOB 2", &ed.params.knob2),
        ("E3", "KNOB 3", &ed.params.knob3),
        ("E4", "KNOB 4", &ed.params.knob4),
        ("E5", "CUTOFF", &ed.params.cutoff),
        ("E6", "RESO", &ed.params.reso),
        ("E7", "FORMANT", &ed.params.formant),
        ("E8", "FM DEPTH", &ed.params.fm_depth),
    ];

    let col_w = content.width() / 8.0;
    for (i, (slot, label, param)) in enc_defs.into_iter().enumerate() {
        let cx = x0 + col_w * (i as f32) + (col_w - 112.0) * 0.5;
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 480.0), vec2(124.0, 186.0)),
            |ui| {
                daw_knob(ui, param, setter, slot, label, KnobSize::Large);
            },
        );
    }
}
