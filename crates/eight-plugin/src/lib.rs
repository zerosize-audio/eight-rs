// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! **eight-rs** — Yamaha FS1R VST3 & CLAP synthesizer plugin built on top of the
//! [FSVR](https://github.com/musicastudio/FSVR) synthesis core (GPLv3) and
//! [`zerosize-ui`](https://github.com/zerosize-audio/ui).

pub mod bg3d;
pub mod editor;
pub mod engine;
pub mod igfx;
pub mod os_files;
pub mod params;
pub mod scale;
pub mod value_entry;
pub mod workbench;
pub mod xmod;

use std::sync::Arc;

use nice_plug::midi::{Channel, Key};
use nice_plug::prelude::*;
use zerosize_xmod::{LateValue, Later, Studio, Wait};

use crate::editor::EditorUi;
use crate::editor::window::EditorWindow;
use crate::engine::{Engine, Shared};
use crate::params::EightParams;
use crate::xmod::Moment;

/// Where a patch load leaves the eight host knobs inside the engine.
const KNOBS_AT_REST: [i32; 8] = [64; 8];

/// What the host sends the synth.
#[derive(Clone, Copy)]
enum Input {
    Midi([u8; 3], usize),
    FxBypass(bool),
}

/// Room for what comes in during the longest wait.
const INPUTS: usize = 8192;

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
    /// While a route moves the synth, it plays this much later, so that the route arrives on time.
    wait: Wait,
    /// Host samples played so far.
    played: u64,
    inputs: Later<Input>,
    macros: LateValue<[f32; 4]>,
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
            wait: Wait::default(),
            played: 0,
            inputs: Later::new(INPUTS),
            macros: LateValue::new(),
        }
    }
}

impl EightPlugin {
    fn send(&mut self, input: Input) {
        match input {
            Input::Midi(bytes, len) => self.engine.send_midi_direct(&bytes[..len]),
            Input::FxBypass(on) => self.engine.set_fx_bypass_direct(on),
        }
    }

    /// Sends the synth something at the host's sample `at`. A full queue loses nothing: it is only early.
    fn send_at(&mut self, at: u64, input: Input) {
        if let Err(input) = self.inputs.push(at, input) {
            self.send(input);
        }
    }
}

/// The MIDI bytes of a host event, and how many of the three are used.
fn midi_message(event: &NoteEvent<()>) -> Option<([u8; 3], usize)> {
    let seven = |value: f32| (value * 127.0).round().clamp(0.0, 127.0) as u8;
    // A host that names no channel means every one, and the synth's first is where it plays.
    let status = |kind: u8, channel: Channel| kind | channel.number().unwrap_or(0) & 0x0F;
    Some(match *event {
        NoteEvent::NoteOn {
            channel,
            key: Key::Number(key),
            velocity,
            ..
        } => (
            [status(0x90, channel), key & 0x7F, seven(velocity).max(1)],
            3,
        ),
        NoteEvent::NoteOff {
            channel,
            key: Key::Number(key),
            velocity,
            ..
        } => ([status(0x80, channel), key & 0x7F, seven(velocity)], 3),
        // No key means every key: all notes off.
        NoteEvent::NoteOff { channel, .. } => ([status(0xB0, channel), 123, 0], 3),
        NoteEvent::PolyPressure {
            channel,
            key: Key::Number(key),
            pressure,
            ..
        } => ([status(0xA0, channel), key & 0x7F, seven(pressure)], 3),
        NoteEvent::MidiChannelPressure {
            channel, pressure, ..
        } => ([0xD0 | channel & 0x0F, seven(pressure), 0], 2),
        NoteEvent::MidiPitchBend { channel, value, .. } => {
            let raw = (value * 16383.0).round().clamp(0.0, 16383.0) as u16;
            let (lsb, msb) = ((raw & 0x7F) as u8, (raw >> 7 & 0x7F) as u8);
            ([0xE0 | channel & 0x0F, lsb, msb], 3)
        }
        NoteEvent::MidiCC {
            channel, cc, value, ..
        } => ([0xB0 | channel & 0x0F, cc & 0x7F, seven(value)], 3),
        NoteEvent::MidiProgramChange {
            channel, program, ..
        } => ([0xC0 | channel & 0x0F, program & 0x7F, 0], 2),
        _ => return None,
    })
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
    type Editor = EditorWindow;

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        let ui = EditorUi::new(Arc::clone(&self.shared), Arc::clone(&self.params));
        Some(EditorWindow::new(ui))
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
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
        self.wait = self.engine.join(&self.params.xmod, self.studio, max_n);
        context.set_latency_samples(self.wait.frames());
        true
    }

    fn reset(&mut self) {
        // Controllers and knobs stay as the host set them.
        while let Some((_, input)) = self.inputs.pop_before(u64::MAX) {
            if !matches!(input, Input::Midi([0x80..0xB0, ..], _)) {
                self.send(input);
            }
        }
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

        // The host hears of it only when it changes.
        let wait = self.wait.frames();
        context.set_latency_samples(wait);
        let now = self.played;
        let due = now + u64::from(wait);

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
        let loaded = self.engine.patch_loads() != self.last_patch_loads;
        if loaded {
            self.last_patch_loads = self.engine.patch_loads();
            self.last_cc = KNOBS_AT_REST;
        }
        for i in 0..8 {
            if cur_cc[i] != self.last_cc[i] {
                self.last_cc[i] = cur_cc[i];
                let value = cur_cc[i].clamp(0, 127) as u8;
                let input = Input::Midi([0xB0, CC_NUMS[i], value], 3);
                // The new patch should not sound without them until they are due.
                if loaded {
                    self.send(input);
                } else {
                    self.send_at(due, input);
                }
            }
        }
        let fx_byp = self.params.fx_bypass.value();
        if fx_byp != self.last_fx_bypass {
            self.last_fx_bypass = fx_byp;
            self.send_at(due, Input::FxBypass(fx_byp));
        }
        while let Some(event) = context.next_event() {
            if let Some((bytes, len)) = midi_message(&event) {
                let at = event.timing().min(num_samples as u32);
                self.send_at(due + u64::from(at), Input::Midi(bytes, len));
            }
        }

        let macros = self.macros.next(now, self.params.macros(), wait);
        let moment = Moment::new(context.transport(), wait, macros);
        self.engine.xmod.follow(moment);
        let offline = context.process_mode() == ProcessMode::Offline;
        self.engine.xmod.set_offline(offline);

        // Play what is due, each at its sample
        let end = now + num_samples as u64;
        let mut cursor = 0usize;
        while let Some((at, input)) = self.inputs.pop_before(end + 1) {
            let timing = at.saturating_sub(now) as usize;
            if timing > cursor {
                self.engine.process_block(
                    &mut self.scratch_l[cursor..timing],
                    &mut self.scratch_r[cursor..timing],
                );
                cursor = timing;
            }
            self.send(input);
        }
        self.played = end;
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

nice_export_clap!(EightPlugin);
nice_export_vst3!(EightPlugin);

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::collections::VecDeque;

    use nice_plug::context::process::SendEventError;
    use nice_plug::midi::VoiceID;
    use zerosize_xmod::{Address, Panel, RouteState};

    use super::*;

    const RATE: f32 = 48_000.0;
    const BLOCK: usize = 256;

    struct Host {
        events: VecDeque<NoteEvent<()>>,
        latency: Cell<u32>,
        transport: Transport,
    }

    impl ActivateContext<EightPlugin> for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn execute(&self, (): ()) {}
        fn set_latency_samples(&self, samples: u32) {
            self.latency.set(samples);
        }
        fn set_current_voice_capacity(&self, _: u32) {}
    }

    impl ProcessContext<EightPlugin> for Host {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Clap
        }
        fn execute_background(&self, (): ()) {}
        fn execute_gui(&self, (): ()) {}
        fn transport(&self) -> &Transport {
            &self.transport
        }
        fn next_event(&mut self) -> Option<NoteEvent<()>> {
            self.events.pop_front()
        }
        fn try_send_event(
            &mut self,
            event: NoteEvent<()>,
        ) -> Result<(), (NoteEvent<()>, SendEventError)> {
            Err((event, SendEventError::NoOutputBuffer))
        }
        fn request_restart(&self) {}
        fn set_latency_samples(&self, samples: u32) {
            self.latency.set(samples);
        }
        fn set_current_voice_capacity(&self, _: u32) {}
    }

    #[test]
    fn host_events_become_midi_bytes() {
        let (timing, voice_id) = (0, VoiceID::Wildcard);
        let (channel, key) = (Channel::Number(2), Key::Number(60));
        let velocity = 1.0;
        let on = NoteEvent::NoteOn {
            timing,
            voice_id,
            channel,
            key,
            velocity,
        };
        assert_eq!(midi_message(&on), Some(([0x92, 60, 127], 3)));
        let off = |channel, key| NoteEvent::NoteOff {
            timing,
            voice_id,
            channel,
            key,
            velocity: 0.0,
        };
        let bytes = midi_message(&off(channel, key));
        assert_eq!(bytes, Some(([0x82, 60, 0], 3)));
        // Every note, without a channel.
        let bytes = midi_message(&off(Channel::Wildcard, Key::Wildcard));
        assert_eq!(bytes, Some(([0xB0, 123, 0], 3)));
    }

    /// The plugin in a host, and what it played.
    struct Track {
        plugin: EightPlugin,
        host: Host,
        out: Vec<f32>,
    }

    impl Track {
        fn new(studio: fn() -> Studio) -> Self {
            let mut track = Self {
                plugin: EightPlugin {
                    studio,
                    ..EightPlugin::default()
                },
                host: Host {
                    events: VecDeque::new(),
                    latency: Cell::new(u32::MAX),
                    transport: Transport::new(RATE),
                },
                out: vec![],
            };
            track.start();
            track
        }

        fn start(&mut self) {
            let config = BufferConfig {
                sample_rate: RATE,
                min_buffer_size: None,
                max_buffer_size: BLOCK as u32,
                process_mode: ProcessMode::Realtime,
            };
            let layout = &EightPlugin::AUDIO_IO_LAYOUTS[0];
            assert!(self.plugin.activate(layout, &config, &mut self.host));
        }

        fn panel(&self) -> Panel {
            self.plugin.params.xmod.panel().unwrap()
        }

        fn port(&self, port: &str) -> Address {
            Address {
                instance: self.panel().id(),
                port: port.to_owned(),
            }
        }

        fn note(&mut self, timing: u32, on: bool) {
            let voice_id = VoiceID::Wildcard;
            let (channel, key, velocity) = (Channel::Number(0), Key::Number(60), 0.8);
            self.host.events.push_back(if on {
                NoteEvent::NoteOn {
                    timing,
                    voice_id,
                    channel,
                    key,
                    velocity,
                }
            } else {
                NoteEvent::NoteOff {
                    timing,
                    voice_id,
                    channel,
                    key,
                    velocity,
                }
            });
        }

        fn play(&mut self) {
            let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
            let mut buffer = Buffer::default();
            // SAFETY: the slices outlive the buffer and have BLOCK samples each.
            unsafe {
                buffer.set_slices(BLOCK, |s| {
                    s.clear();
                    s.extend([&mut left[..], &mut right[..]]);
                });
            }
            let mut aux = AuxiliaryBuffers {
                inputs: &mut [],
                outputs: &mut [],
            };
            self.plugin.process(&mut buffer, &mut aux, &mut self.host);
            self.out.extend(left);
        }
    }

    /// Plays a note at sample 1100 of the last track until 3100, and returns the tracks.
    fn song(tracks: &mut [Track]) {
        for block in 0..40 {
            let track = tracks.last_mut().unwrap();
            match block {
                4 => track.note(76, true),
                12 => track.note(28, false),
                _ => {}
            }
            for track in &mut *tracks {
                track.panel().tick();
                track.play();
            }
        }
    }

    fn tracks(studio: fn() -> Studio) -> [Track; 2] {
        [Track::new(studio), Track::new(studio)]
    }

    #[test]
    fn only_a_synth_that_is_modulated_waits_and_the_host_knows() {
        thread_local!(static STUDIO: Studio = Studio::loopback());
        let studio = || STUDIO.with(Studio::clone);
        let mut plain = tracks(studio);
        song(&mut plain);
        let plain = plain.map(|t| (t.host.latency.get(), t.out));
        assert_eq!((plain[0].0, plain[1].0), (0, 0));

        let mut moved = tracks(studio);
        let [from, to] = &moved;
        // The LFO of a part that is off does nothing, so the notes can be compared.
        let (source, dest) = (from.port("xmod.audio"), to.port("part.4.volume"));
        to.panel().connect(source, dest, 1.0).unwrap();
        for t in &moved {
            t.panel().tick();
        }
        song(&mut moved);
        assert_eq!(moved[0].host.latency.get(), 0, "it only sends");
        let wait = moved[1].host.latency.get() as usize;
        assert_eq!(wait, (BLOCK + 192).next_multiple_of(64));
        assert_eq!(moved[1].panel().status()[0].state, RouteState::Live);

        assert!(plain[1].1.iter().any(|x| x.abs() > 0.01));
        let first = |x: &[f32]| x.iter().position(|x| x.abs() > 1e-4).unwrap();
        assert_eq!(first(&moved[1].out), first(&plain[1].1) + wait);

        // The host may start the plugin again because of it, and gets the same number.
        moved[1].start();
        assert_eq!(moved[1].host.latency.get() as usize, wait);
    }

    #[test]
    fn a_reset_forgets_the_notes_that_wait_but_not_the_knobs() {
        let mut track = Track::new(Studio::loopback);
        for input in [
            Input::Midi([0x90, 60, 100], 3),
            Input::Midi([0xB0, 74, 90], 3),
            Input::FxBypass(true),
        ] {
            track.plugin.send_at(5_000, input);
        }
        track.plugin.reset();
        assert!(track.plugin.inputs.is_empty());
        assert!(
            track
                .plugin
                .shared
                .fx_bypass
                .load(std::sync::atomic::Ordering::Relaxed)
        );
        (0..30).for_each(|_| track.play());
        assert!(track.out.iter().all(|x| x.abs() < 1e-4));
    }
}
