// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! **eight-rs** — Yamaha FS1R VST3 & CLAP synthesizer plugin built on top of the
//! [FSVR](https://github.com/musicastudio/FSVR) synthesis core (GPLv3) and
//! [`zerosize-ui`](https://github.com/zerosize-audio/ui).

// `nih_export_vst3!` expands `vst3_com::vtable!`, which ends an expression in a semicolon. The macro
// is in the vst3-sys dependency, so it can't be fixed here. The lint is newer than our minimum Rust.
#![allow(unknown_lints, semicolon_in_expressions_from_non_local_macros)]

pub mod bg3d;
pub mod editor;
pub mod engine;
pub mod igfx;
#[cfg(target_os = "macos")]
mod mac_dialog;
pub mod os_files;
pub mod params;
pub mod scale;
pub mod value_entry;
pub mod workbench;
pub mod xmod;

use std::sync::Arc;

use nih_plug::prelude::*;
use nih_plug_egui::create_egui_editor;
use zerosize_xmod::Studio;

use crate::editor::EditorUi;
use crate::engine::{Engine, Shared};
use crate::params::{EightParams, fs1r_skin};
use crate::xmod::Moment;

/// Where a patch load leaves the eight host knobs inside the engine.
const KNOBS_AT_REST: [i32; 8] = [64; 8];

pub struct EightPlugin {
    params: Arc<EightParams>,
    shared: Arc<Shared>,
    engine: Engine,
    /// What the engine last got from each host knob.
    last_cc: [i32; 8],
    last_patch_loads: u64,
    last_fx_bypass: bool,
    scratch_l: Vec<f32>,
    scratch_r: Vec<f32>,
    /// Where the synth meets the others.
    studio: fn() -> Studio,
}

impl Default for EightPlugin {
    fn default() -> Self {
        let params = Arc::new(EightParams::default());
        let shared = Arc::new(Shared::new());
        if let Some(saved) = params.load_patch() {
            shared.publish_patch(saved);
        }
        params
            .persisted_sysex
            .follow(Arc::clone(&shared.engine_dump));
        let mut engine = Engine::new(Arc::clone(&shared));
        engine.setup(&os_files::load_settings());

        Self {
            params,
            shared,
            engine,
            last_cc: KNOBS_AT_REST,
            last_patch_loads: 0,
            last_fx_bypass: false,
            scratch_l: vec![0.0; 2048],
            scratch_r: vec![0.0; 2048],
            studio: zerosize_xmod_link::studio,
        }
    }
}

impl Plugin for EightPlugin {
    const NAME: &'static str = "eight-rs";
    const VENDOR: &'static str = "Zerosize Audio";
    const URL: &'static str = env!("CARGO_PKG_REPOSITORY");
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: None,
        main_output_channels: NonZeroU32::new(2),
        aux_input_ports: &[],
        aux_output_ports: &[],
        names: PortNames::const_default(),
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::None;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let params = Arc::clone(&self.params);
        let shared = Arc::clone(&self.shared);
        let editor_state = Arc::clone(&self.params.editor_state);

        create_egui_editor(
            editor_state,
            EditorUi::new(shared, params),
            |ctx, state| {
                zerosize_ui::install(ctx, fs1r_skin());
                state.bg3d.reset_gl_context();
            },
            move |ctx, setter, state| {
                scale::apply_zoom(ctx, &state.params.editor_state);
                state.show(ctx, Some(setter));
            },
        )
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        self.engine
            .set_sample_rate(f64::from(buffer_config.sample_rate));
        if let Some(saved) = self.params.load_patch() {
            self.shared.push_state(&saved);
            self.engine.drain_commands();
            self.shared.publish_patch(saved);
        }
        let max_n = buffer_config.max_buffer_size as usize;
        if self.scratch_l.len() < max_n {
            self.scratch_l.resize(max_n, 0.0);
            self.scratch_r.resize(max_n, 0.0);
        }
        self.engine.join(&self.params.xmod, self.studio, max_n);
        true
    }

    fn reset(&mut self) {
        self.engine.all_notes_off();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        const CC_NUMS: [u8; 8] = [16, 17, 18, 19, 74, 71, 14, 15];
        let num_samples = buffer.samples();
        if num_samples == 0 {
            return ProcessStatus::Normal;
        }

        // Sync DAW-automated master performance encoders (E1..E8 -> FSVR CCs)
        let cur_cc = [
            self.params.knob1.value(),
            self.params.knob2.value(),
            self.params.knob3.value(),
            self.params.knob4.value(),
            self.params.cutoff.value(),
            self.params.reso.value(),
            self.params.formant.value(),
            self.params.fm_depth.value(),
        ];
        // A patch load drops the knobs' offsets inside the engine, but the host still shows them:
        // send every knob that isn't at rest again.
        self.engine.drain_commands();
        if self.engine.patch_loads() != self.last_patch_loads {
            self.last_patch_loads = self.engine.patch_loads();
            self.last_cc = KNOBS_AT_REST;
        }
        for i in 0..8 {
            if cur_cc[i] != self.last_cc[i] {
                self.last_cc[i] = cur_cc[i];
                let msg = [0xB0, CC_NUMS[i], cur_cc[i].clamp(0, 127) as u8];
                self.engine.send_midi_direct(&msg);
            }
        }
        let fx_byp = self.params.fx_bypass.value();
        if fx_byp != self.last_fx_bypass {
            self.last_fx_bypass = fx_byp;
            self.engine.set_fx_bypass_direct(fx_byp);
        }

        let moment = Moment::new(context.transport(), self.params.macros());
        self.engine.xmod.follow(moment);

        // Forward incoming MIDI events (sample-accurate chunking)
        let mut cursor = 0usize;
        while let Some(ev) = context.next_event() {
            let timing = (ev.timing() as usize).min(num_samples);
            if timing > cursor {
                self.engine.process_block(
                    &mut self.scratch_l[cursor..timing],
                    &mut self.scratch_r[cursor..timing],
                );
                cursor = timing;
            }
            match ev {
                NoteEvent::NoteOn {
                    channel,
                    note,
                    velocity,
                    ..
                } => {
                    let v = (velocity * 127.0).round().clamp(1.0, 127.0) as u8;
                    self.engine
                        .send_midi_direct(&[0x90 | (channel & 0x0F), note & 0x7F, v]);
                }
                NoteEvent::NoteOff {
                    channel,
                    note,
                    velocity,
                    ..
                } => {
                    let v = (velocity * 127.0).round().clamp(0.0, 127.0) as u8;
                    self.engine
                        .send_midi_direct(&[0x80 | (channel & 0x0F), note & 0x7F, v]);
                }
                NoteEvent::PolyPressure {
                    channel,
                    note,
                    pressure,
                    ..
                } => {
                    let v = (pressure * 127.0).round().clamp(0.0, 127.0) as u8;
                    self.engine
                        .send_midi_direct(&[0xA0 | (channel & 0x0F), note & 0x7F, v]);
                }
                NoteEvent::MidiChannelPressure {
                    channel, pressure, ..
                } => {
                    let v = (pressure * 127.0).round().clamp(0.0, 127.0) as u8;
                    self.engine.send_midi_direct(&[0xD0 | (channel & 0x0F), v]);
                }
                NoteEvent::MidiPitchBend { channel, value, .. } => {
                    let raw = (value * 16383.0).round().clamp(0.0, 16383.0) as u16;
                    let lsb = (raw & 0x7F) as u8;
                    let msb = ((raw >> 7) & 0x7F) as u8;
                    self.engine
                        .send_midi_direct(&[0xE0 | (channel & 0x0F), lsb, msb]);
                }
                NoteEvent::MidiCC {
                    channel, cc, value, ..
                } => {
                    let v = (value * 127.0).round().clamp(0.0, 127.0) as u8;
                    self.engine
                        .send_midi_direct(&[0xB0 | (channel & 0x0F), cc & 0x7F, v]);
                }
                NoteEvent::MidiProgramChange {
                    channel, program, ..
                } => {
                    self.engine
                        .send_midi_direct(&[0xC0 | (channel & 0x0F), program & 0x7F]);
                }
                _ => {}
            }
        }
        if cursor < num_samples {
            self.engine.process_block(
                &mut self.scratch_l[cursor..num_samples],
                &mut self.scratch_r[cursor..num_samples],
            );
        }

        let out = buffer.as_slice();
        if out.len() >= 2 {
            out[0][..num_samples].copy_from_slice(&self.scratch_l[..num_samples]);
            out[1][..num_samples].copy_from_slice(&self.scratch_r[..num_samples]);
        }

        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for EightPlugin {
    const CLAP_ID: &'static str = "audio.zerosize.eight-rs";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Yamaha FS1R 8-operator FM & formant synthesizer built on FSVR (GPLv3)");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for EightPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"ZSizeEightRsFS1R";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_clap!(EightPlugin);
nih_export_vst3!(EightPlugin);
