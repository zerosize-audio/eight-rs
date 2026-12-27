// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! `PARTS` tab: 4-Part Performance multitimbral mixer (enable, voice mode,
//! polyphony reserve, volume, pan, tune, note limits, portamento, sends) + 8 Controller Sets.

use eight_core::sysex::CTRL_DESTS;
use nih_plug_egui::egui::{Pos2, Rect, Ui, vec2};
use zerosize_ui::{Capsule, KnobSize, Label, Segment, Switch, rule};

use super::{EditorUi, KnobSpec, at, byte_knob, enum_stepper};
use crate::value_entry;

const PART_TABS: [&str; 4] = ["PART 1", "PART 2", "PART 3", "PART 4"];
const CTRL_TABS: [&str; 8] = ["C1", "C2", "C3", "C4", "C5", "C6", "C7", "C8"];
const VOICE_MODES: [&str; 2] = ["MONO", "POLY"];
const PORTA_MODES: [&str; 2] = ["FINGERED", "FULLTIME"];
const SHORT_CTRL_SOURCES: [&str; 14] = [
    "KN 1", "KN 2", "KN 3", "KN 4", "MC 1", "MC 2", "PBEND", "CAT", "PAT", "FC", "BC", "MC 3",
    "MOD W", "MC 4",
];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    let x0 = content.left();
    let y0 = content.top();
    let p = ed.active_part;

    // ---- Top Bar: Part Selector + Performance Master Controls ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(content.width(), 44.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                ui.add(Segment::new(&mut ed.active_part, &PART_TABS).caption("EDIT"));

                let mut enabled = ed.patch.part(p, 0x04) != 0x7F && ed.patch.part(p, 0x01) != 0;
                let prev_en = enabled;
                ui.add(Capsule::new(&mut enabled, "PART ACTIVE"));
                if enabled != prev_en {
                    // Only the channel turns a part off, so it keeps its bank. Turned on again, it
                    // gets the channel it was loaded with.
                    let channel = match ed.reference.part(p, 0x04) {
                        _ if !enabled => 0x7F,
                        0x7F => 0x10,
                        loaded => loaded,
                    };
                    if enabled && ed.patch.part(p, 0x01) == 0 {
                        let syx = ed.patch.set_part(p, 0x01, 1);
                        ed.send_sysex_and_persist(&syx);
                    }
                    let syx = ed.patch.set_part(p, 0x04, channel);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut flt_sw = ed.patch.part(p, 0x07) != 0;
                let prev_flt = flt_sw;
                ui.add(Capsule::new(&mut flt_sw, "FILTER ON"));
                if flt_sw != prev_flt {
                    let syx = ed.patch.set_part(p, 0x07, u8::from(flt_sw));
                    ed.send_sysex_and_persist(&syx);
                }

                let mut ins_sw = ed.patch.part(p, 0x14) != 0;
                let prev_ins = ins_sw;
                ui.add(Capsule::new(&mut ins_sw, "INSERTION FX"));
                if ins_sw != prev_ins {
                    let syx = ed.patch.set_part(p, 0x14, u8::from(ins_sw));
                    ed.send_sysex_and_persist(&syx);
                }

                let mut mode = usize::from(ed.patch.part(p, 0x05) & 1);
                let prev_m = mode;
                ui.add(Switch::new(&mut mode, &VOICE_MODES).size(130.0, 30.0));
                if mode != prev_m {
                    let syx = ed.patch.set_part(p, 0x05, mode as u8);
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

    // ---- Row 1: Part Mix, Pitch, Balance & Sends (8 Medium Knobs) ----
    let row1: [(usize, &str, i32, i32, bool); 8] = [
        (0x0B, "VOLUME", 0, 127, false),
        (0x0E, "PAN", 1, 127, true),
        (0x0A, "V/U BAL", 0, 127, true),
        (0x08, "SHIFT", 0, 48, true),
        (0x09, "DETUNE", 0, 127, true),
        (0x11, "DRY LVL", 0, 127, false),
        (0x13, "REV SEND", 0, 127, false),
        (0x12, "VAR SEND", 0, 127, false),
    ];
    let col8 = content.width() / 8.0;
    for (i, (idx, label, lo, hi, signed)) in row1.into_iter().enumerate() {
        let mut val = ed.patch.part(p, idx);
        let st = ed.reference.part(p, idx);
        let fmt_shift = |v: i32| format!("{:+}", v - 24);
        let fmt_bi = |v: i32| format!("{:+}", v - 64);
        let fmt: Option<&dyn Fn(i32) -> String> = match idx {
            0x08 => Some(&fmt_shift),
            0x0E | 0x0A | 0x09 => Some(&fmt_bi),
            _ => None,
        };
        let cx = x0 + col8 * (i as f32) + (col8 - 96.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Medium,
            label,
            signed,
            fmt,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 68.0), vec2(104.0, 138.0)),
            |ui| {
                if byte_knob(ui, &mut val, st, &spec, ("pt1", p, idx)) {
                    let syx = ed.patch.set_part(p, idx, val);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    // ---- Row 2: Part Limits, Portamento, Bend, Note Reserve & Offsets (8 Small Knobs) ----
    let row2: [(usize, &str, i32, i32, bool); 8] = [
        (0x00, "RESERVE", 0, 32, false),
        (0x0F, "NOTE LO", 0, 127, false),
        (0x10, "NOTE HI", 0, 127, false),
        (0x25, "PORTA TM", 0, 127, false),
        (0x26, "PB UP", 16, 88, true),
        (0x27, "PB DN", 16, 88, true),
        (0x1A, "ATK OFS", 0, 127, true),
        (0x1C, "REL OFS", 0, 127, true),
    ];
    for (i, (idx, label, lo, hi, signed)) in row2.into_iter().enumerate() {
        let mut val = ed.patch.part(p, idx);
        let st = ed.reference.part(p, idx);
        let fmt_note = |v: i32| value_entry::format_midi_note(v, false);
        let fmt_bi = |v: i32| format!("{:+}", v - 64);
        let fmt: Option<&dyn Fn(i32) -> String> = match idx {
            0x0F | 0x10 => Some(&fmt_note),
            0x26 | 0x27 | 0x1A | 0x1C => Some(&fmt_bi),
            _ => None,
        };
        let cx = x0 + col8 * (i as f32) + (col8 - 76.0) * 0.5;
        let spec = KnobSpec {
            min: lo,
            max: hi,
            size: KnobSize::Small,
            label,
            signed,
            fmt,
        };
        at(
            ui,
            Rect::from_min_size(Pos2::new(cx, y0 + 216.0), vec2(84.0, 114.0)),
            |ui| {
                if byte_knob(ui, &mut val, st, &spec, ("pt2", p, idx)) {
                    let syx = ed.patch.set_part(p, idx, val);
                    ed.send_sysex_and_persist(&syx);
                }
            },
        );
    }

    // Portamento switch/mode row
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 340.0), vec2(content.width(), 40.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                let pbyte = ed.patch.part(p, 0x24);
                let mut porta_on = (pbyte & 1) != 0;
                let mut porta_mode = usize::from((pbyte >> 1) & 1);
                let prev_on = porta_on;
                let prev_pm = porta_mode;
                ui.add(Capsule::new(&mut porta_on, "PORTAMENTO"));
                ui.add(Switch::new(&mut porta_mode, &PORTA_MODES).size(190.0, 30.0));
                if porta_on != prev_on || porta_mode != prev_pm {
                    let next = (u8::from(porta_on)) | ((porta_mode as u8) << 1);
                    let syx = ed.patch.set_part(p, 0x24, next);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut pv = i32::from(ed.patch.perf_c(0x10));
                let pst = ed.reference.perf_c(0x10);
                ui.add_space(28.0);
                ui.add(Label::caption("PERF MASTER VOL"));
                if ui
                    .add(
                        zerosize_ui::NumberField::new(&mut pv, 0..=127, "perf-vol")
                            .default(i32::from(pst)),
                    )
                    .changed()
                {
                    let syx = ed.patch.set_perf_c(0x10, pv.clamp(0, 127) as u8);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 390.0), vec2(content.width(), 12.0)),
        |ui| {
            rule(ui);
        },
    );

    // ---- Bottom Half: 8 Performance Controller Sets (Source Matrix -> Destination -> Depth) ----
    let cs = ed.active_ctrl;
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 410.0), vec2(content.width(), 38.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                ui.add(Label::section("CONTROLLER SETS"));
                ui.add(Segment::new(&mut ed.active_ctrl, &CTRL_TABS).caption("SET"));
            });
        },
    );

    // Destination + Depth + Part Routing toggles
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0 + 462.0), vec2(520.0, 140.0)),
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 24.0;
                let mut dest =
                    usize::from(ed.patch.perf_c(0x40 + cs) & 0x3F).min(CTRL_DESTS.len() - 1);
                let st_dest =
                    usize::from(ed.reference.perf_c(0x40 + cs) & 0x3F).min(CTRL_DESTS.len() - 1);
                if enum_stepper(
                    ui,
                    ("cdest", cs),
                    "DESTINATION",
                    &mut dest,
                    st_dest,
                    &CTRL_DESTS,
                    230.0,
                ) {
                    let syx = ed.patch.set_perf_c(0x40 + cs, dest as u8);
                    ed.send_sysex_and_persist(&syx);
                }

                let mut depth = ed.patch.perf_c(0x48 + cs);
                let st_depth = ed.reference.perf_c(0x48 + cs);
                let fmt_bi = |v: i32| format!("{:+}", v - 64);
                let spec = KnobSpec {
                    min: 0,
                    max: 127,
                    size: KnobSize::Medium,
                    label: "DEPTH",
                    signed: true,
                    fmt: Some(&fmt_bi),
                };
                if byte_knob(ui, &mut depth, st_depth, &spec, ("cdepth", cs)) {
                    let syx = ed.patch.set_perf_c(0x48 + cs, depth);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );

    // 14 Source Bit Toggles + 4 Part Switches
    at(
        ui,
        Rect::from_min_size(
            Pos2::new(x0 + 390.0, y0 + 462.0),
            vec2(content.width() - 390.0, 210.0),
        ),
        |ui| {
            ui.add(Label::caption("CONTROLLER SOURCES (MULTI-SELECT)"));
            ui.add_space(6.0);
            let mut bits = ed.patch.perf_c_wide(0x30 + cs * 2);
            let prev_bits = bits;
            for row in 0..2 {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for col in 0..7 {
                        let b = row * 7 + col;
                        let mut on = (bits & (1u16 << b)) != 0;
                        ui.add(Capsule::new(&mut on, SHORT_CTRL_SOURCES[b]));
                        if on {
                            bits |= 1u16 << b;
                        } else {
                            bits &= !(1u16 << b);
                        }
                    }
                });
                ui.add_space(6.0);
            }
            if bits != prev_bits {
                let syx = ed.patch.set_perf_c_wide(0x30 + cs * 2, bits);
                ed.send_sysex_and_persist(&syx);
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.add(Label::caption("TARGET PARTS"));
                let mut pmask = ed.patch.perf_c(0x28 + cs);
                let prev_pm = pmask;
                for (pt_i, &tab_lbl) in PART_TABS.iter().enumerate() {
                    let mut on = (pmask & (1u8 << pt_i)) != 0;
                    ui.add(Capsule::new(&mut on, tab_lbl));
                    if on {
                        pmask |= 1u8 << pt_i;
                    } else {
                        pmask &= !(1u8 << pt_i);
                    }
                }
                if pmask != prev_pm {
                    let syx = ed.patch.set_perf_c(0x28 + cs, pmask);
                    ed.send_sysex_and_persist(&syx);
                }
            });
        },
    );
}
