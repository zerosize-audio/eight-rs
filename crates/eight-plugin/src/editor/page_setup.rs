// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Mandatory `SETUP` tab: BYO FS1R v1.20 EPROM loader (with `.zip` auto-extraction),
//! `.syx` import/export, FSVR engine quality/polyphony options, live telemetry, 3D backdrop toggle,
//! UI zoom scale, and FSVR GPLv3 attribution disclosure.

use std::sync::atomic::Ordering;

use eight_core::FsvrDevice;
use nih_plug_egui::egui::{Pos2, Rect, Ui, vec2};
use zerosize_ui::{Button, Capsule, Field, Label, Readout, Switch, body, note, rule};

use super::{EditorUi, at};
use crate::engine::EngineCmd;
use crate::os_files;
use crate::scale;

const POLY_OPTS: [&str; 4] = ["32", "64", "96", "128"];
const POLY_VALS: [i32; 4] = [32, 64, 96, 128];
const SPEED_OPTS: [&str; 4] = ["FULL", "GOOD", "FAST", "FASTEST"];
const SCALE_OPTS: [&str; 4] = ["60%", "75%", "100%", "125%"];
const SCALE_VALS: [f32; 4] = [0.60, 0.75, 1.0, 1.25];

pub fn show(ed: &mut EditorUi, ui: &mut Ui, content: Rect) {
    let x0 = content.left();
    let y0 = content.top();
    let left_w = 570.0;
    let right_x = x0 + left_w + 48.0;
    let right_w = content.right() - right_x;

    // ---- LEFT COLUMN: BYO EPROM & SysEx Files + Attribution ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(x0, y0), vec2(left_w, content.height())),
        |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.add(Label::section("BRING-YOUR-OWN FS1R EPROM (OPTIONAL)"));
            rule(ui);
            body(
                ui,
                "eight-rs starts immediately with clean algorithmic Init patches. Load a 2 MB v1.20 EPROM image dumped from your own FS1R (.bin / .rom / .zip) to unlock all 384 factory Performances, 1,408 Voices, and 90 Formant Sequences. You can also drop it on this window.",
            );

            let path_str = ed.settings.eprom_path.as_ref().map_or_else(
                || "(NO EPROM CONFIGURED)".to_owned(),
                |p| p.display().to_string(),
            );
            ui.add(Field::new(&path_str).width(left_w));

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if ui
                    .add(Button::new("CHOOSE EPROM / .ZIP").strong(true))
                    .clicked()
                {
                    os_files::pick_file_async(
                        "Select FS1R v1.20 EPROM (.bin/.rom/.zip)",
                        &["bin", "rom", "zip"],
                        ed.eprom_tx.clone(),
                    );
                }
                if ui
                    .add_enabled(ed.settings.eprom_path.is_some(), Button::new("RELOAD"))
                    .clicked()
                    && let Some(p) = ed.settings.eprom_path.clone()
                {
                    ed.load_eprom(p);
                }
            });
            note(ui, ed.rom_status());

            ui.add_space(12.0);
            ui.add(Label::section("PATCH SYSEX I/O"));
            rule(ui);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if ui.add(Button::new("IMPORT .SYX")).clicked() {
                    os_files::pick_file_async(
                        "Import FS1R / DX7 SysEx",
                        &["syx"],
                        ed.syx_in_tx.clone(),
                    );
                }
                if ui.add(Button::new("EXPORT .SYX")).clicked() {
                    let default_name =
                        format!("{}.syx", ed.patch.perf_name().trim().replace(' ', "_"));
                    os_files::save_file_async(
                        "Export FS1R SysEx",
                        default_name,
                        &["syx"],
                        ed.syx_out_tx.clone(),
                    );
                }
            });

            ui.add_space(18.0);
            ui.add(Label::section("CORE ATTRIBUTION & LICENSE"));
            rule(ui);
            body(
                ui,
                "eight-rs, copyright © 2026 Zerosize Audio. Synthesis core: FSVR, by Musica Studio and contributors. Free software under the GNU GPL v3.0: you may share and change it under that license. It comes with NO WARRANTY. License, source and credits: github.com/zerosize-audio/eight-rs. Not affiliated with Yamaha.",
            );
            if let Some(msg) = &ed.status_msg {
                note(ui, msg);
            }
        },
    );

    // ---- RIGHT COLUMN: FSVR Engine Settings, Live Telemetry & Display ----
    at(
        ui,
        Rect::from_min_size(Pos2::new(right_x, y0), vec2(right_w, content.height())),
        |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            ui.add(Label::section("FSVR ENGINE OPTIONS"));
            rule(ui);

            // Polyphony
            let mut poly_idx = POLY_VALS
                .iter()
                .position(|&v| v == ed.settings.polyphony)
                .unwrap_or(1);
            let prev_poly = poly_idx;
            zerosize_ui::settings_row(ui, "POLYPHONY", 190.0, |ui| {
                ui.add(Switch::new(&mut poly_idx, &POLY_OPTS).size(260.0, 30.0));
            });
            if poly_idx != prev_poly {
                ed.settings.polyphony = POLY_VALS[poly_idx];
                os_files::save_settings(&ed.settings);
                ed.shared
                    .push_cmd(EngineCmd::SetPolyphony(ed.settings.polyphony));
            }

            // Quality / Speed tier
            let mut spd_idx = (ed.settings.speed_tier as usize).min(3);
            let prev_spd = spd_idx;
            zerosize_ui::settings_row(ui, "QUALITY / SPEED", 190.0, |ui| {
                ui.add(Switch::new(&mut spd_idx, &SPEED_OPTS).size(320.0, 30.0));
            });
            if spd_idx != prev_spd {
                ed.settings.speed_tier = spd_idx as i32;
                os_files::save_settings(&ed.settings);
                ed.shared
                    .push_cmd(EngineCmd::SetSpeed(ed.settings.speed_tier));
            }

            // Filter Voices / 14-bit Bend / Cutoff Glide
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let mut f32_on = ed.settings.filter_poly32;
                let mut b14 = ed.settings.bend14;
                let mut glide = ed.settings.cutoff_glide;
                let prev = (f32_on, b14, glide);
                ui.add(Capsule::new(&mut f32_on, "32 FILTER VOICES"));
                ui.add(Capsule::new(&mut b14, "14-BIT BEND"));
                ui.add(Capsule::new(&mut glide, "CUTOFF GLIDE"));
                if (f32_on, b14, glide) != prev {
                    ed.settings.filter_poly32 = f32_on;
                    ed.settings.bend14 = b14;
                    ed.settings.cutoff_glide = glide;
                    os_files::save_settings(&ed.settings);
                    ed.shared.push_cmd(EngineCmd::SetFilterPoly32(f32_on));
                    ed.shared.push_cmd(EngineCmd::SetBend14(b14));
                    ed.shared.push_cmd(EngineCmd::SetCutoffGlide(glide));
                }
            });

            let mut dac = ed.settings.dac;
            let dac_lbl = if dac { "ON" } else { "OFF" };
            zerosize_ui::settings_row(ui, "DAC EMULATION", 190.0, |ui| {
                ui.add(Capsule::new(&mut dac, dac_lbl));
            });
            if dac != ed.settings.dac {
                ed.settings.dac = dac;
                os_files::save_settings(&ed.settings);
                ed.shared.push_cmd(EngineCmd::SetDac(dac));
            }

            ui.add_space(10.0);
            ui.add(Label::section("DISPLAY & 3D CAD BACKDROP"));
            rule(ui);

            let mut bg_on = ed.settings.bg3d_enabled;
            let prev_bg = bg_on;
            let bg_lbl = if bg_on { "VISIBLE" } else { "HIDDEN" };
            zerosize_ui::settings_row(ui, "3D HARDWARE CAD", 190.0, |ui| {
                ui.add(Capsule::new(&mut bg_on, bg_lbl));
            });
            if bg_on != prev_bg {
                ed.settings.bg3d_enabled = bg_on;
                ed.bg3d.set_visible(bg_on);
                os_files::save_settings(&ed.settings);
            }

            let mut sc_idx = SCALE_VALS
                .iter()
                .enumerate()
                .min_by(|a, b| {
                    (a.1 - ed.settings.ui_scale)
                        .abs()
                        .total_cmp(&(b.1 - ed.settings.ui_scale).abs())
                })
                .map_or(0, |(i, _)| i);
            let prev_sc = sc_idx;
            zerosize_ui::settings_row(ui, "WINDOW SCALE", 190.0, |ui| {
                ui.add(Switch::new(&mut sc_idx, &SCALE_OPTS).size(280.0, 30.0));
            });
            if sc_idx != prev_sc {
                let s = SCALE_VALS[sc_idx];
                ed.settings.ui_scale = s;
                os_files::save_settings(&ed.settings);
                ed.params
                    .editor_state
                    .set_requested_size(scale::size_for(s));
            }

            ui.add_space(10.0);
            ui.add(Label::section("LIVE TELEMETRY"));
            rule(ui);
            let voices = ed.shared.active_voices.load(Ordering::Relaxed);
            let chans = ed.shared.rendering_channels.load(Ordering::Relaxed);
            let midi_rx = ed.shared.midi_rx_count.load(Ordering::Relaxed);
            let syx_tx = ed.shared.sysex_tx_count.load(Ordering::Relaxed);
            let rt_txt = format!("{:.1}× RT", ed.rt_display);
            let v_txt = format!("{voices} / {}", ed.settings.polyphony);
            let ch_txt = format!("{chans}");
            let io_txt = format!("RX {midi_rx} · SYX {syx_tx}");

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                ui.add(Readout::new(
                    "SIMD",
                    &FsvrDevice::simd_name().to_uppercase(),
                ));
                ui.add(Readout::new("SPEED", &rt_txt));
                ui.add(Readout::new("VOICES", &v_txt).accent(voices > 0));
            });
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 28.0;
                ui.add(Readout::new("ACTIVE CH", &ch_txt));
                ui.add(Readout::new("MIDI / SYSEX", &io_txt));
            });
        },
    );
}
