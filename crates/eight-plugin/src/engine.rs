// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Real-time audio engine wrapper around `eight_core::FsvrDevice`, lock-free `AnalyzerRing`,
//! MIDI/SysEx command bridge, and live telemetry/meter snapshots for the `zerosize-ui` editor.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eight_core::dac::Dac;
use eight_core::{Fs1rState, FsvrDevice};
use zerosize_xmod::{Studio, Wait};

use crate::os_files::UserSettings;
use crate::workbench;
use crate::xmod::{Patched, Renderer, Seat};

pub const ANALYZER_RING_LEN: usize = 16_384; // power of two (~341 ms at 48 kHz)

/// Lock-free stereo audio ring buffer tapped directly from `process()`.
pub struct AnalyzerRing {
    left: Box<[AtomicU32]>,
    right: Box<[AtomicU32]>,
    write_pos: AtomicU64,
    sample_rate_bits: AtomicU32,
}

impl Default for AnalyzerRing {
    fn default() -> Self {
        Self::new()
    }
}

impl AnalyzerRing {
    #[must_use]
    pub fn new() -> Self {
        let left = (0..ANALYZER_RING_LEN)
            .map(|_| AtomicU32::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        let right = (0..ANALYZER_RING_LEN)
            .map(|_| AtomicU32::new(0))
            .collect::<Vec<_>>()
            .into_boxed_slice();
        Self {
            left,
            right,
            write_pos: AtomicU64::new(0),
            sample_rate_bits: AtomicU32::new(48_000.0_f32.to_bits()),
        }
    }

    pub fn set_sample_rate(&self, sr: f32) {
        self.sample_rate_bits
            .store(sr.max(8_000.0).to_bits(), Ordering::Relaxed);
    }

    #[must_use]
    pub fn sample_rate(&self) -> f32 {
        f32::from_bits(self.sample_rate_bits.load(Ordering::Relaxed))
    }

    #[inline]
    pub fn push(&self, l: f32, r: f32) {
        let wp = self.write_pos.load(Ordering::Relaxed);
        let idx = (wp as usize) & (ANALYZER_RING_LEN - 1);
        self.left[idx].store(l.to_bits(), Ordering::Relaxed);
        self.right[idx].store(r.to_bits(), Ordering::Relaxed);
        self.write_pos.store(wp.wrapping_add(1), Ordering::Release);
    }

    pub fn snapshot_latest(&self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len()).min(ANALYZER_RING_LEN);
        let wp = self.write_pos.load(Ordering::Acquire);
        let start = wp.wrapping_sub(n as u64);
        for i in 0..n {
            let idx = (start.wrapping_add(i as u64) as usize) & (ANALYZER_RING_LEN - 1);
            out_l[i] = f32::from_bits(self.left[idx].load(Ordering::Relaxed));
            out_r[i] = f32::from_bits(self.right[idx].load(Ordering::Relaxed));
        }
    }
}

/// A short MIDI or parameter message, held in place so that the audio thread has nothing to free.
#[derive(Clone, Copy, Debug)]
pub struct ShortMidi {
    len: u8,
    bytes: [u8; 12],
}

impl ShortMidi {
    /// `None` if `message` is longer than any parameter change.
    #[must_use]
    pub fn new(message: &[u8]) -> Option<Self> {
        let mut bytes = [0; 12];
        bytes.get_mut(..message.len())?.copy_from_slice(message);
        Some(Self {
            len: message.len() as u8,
            bytes,
        })
    }

    #[must_use]
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..usize::from(self.len)]
    }
}

/// Commands queued from the UI thread to the audio/FSVR engine.
pub enum EngineCmd {
    Midi(ShortMidi),
    /// A whole patch, as the bulk dumps `Fs1rState::to_sysex_stream` makes.
    SetState(Box<[u8]>),
    /// Play on this device from now on (it has the EPROM loaded).
    SwapDevice(FsvrDevice),
    SetPolyphony(i32),
    SetFilterPoly32(bool),
    SetSpeed(i32),
    SetBend14(bool),
    SetCutoffGlide(bool),
    /// The FS1R's output stage, behind the engine.
    SetDac(bool),
    SetFxBypass(bool),
    AllNotesOff,
    Audition(bool),
}

/// Live visual telemetry published by the engine for the GUI.
#[derive(Clone, Copy, Debug)]
pub struct Telemetry {
    pub op_levels: [[[f32; 8]; 2]; 4],
    pub part_peaks: [f32; 4],
    pub op_wave: [f32; 128],
    pub op_wave_part: usize,
    pub op_wave_idx: usize,
    pub fseq_frames: i32,
    pub fseq_pos: i32,
    pub fseq_part: i32,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            op_levels: [[[-200.0; 8]; 2]; 4],
            part_peaks: [0.0; 4],
            op_wave: [0.0; 128],
            op_wave_part: 0,
            op_wave_idx: 0,
            fseq_frames: 0,
            fseq_pos: 0,
            fseq_part: -1,
        }
    }
}

/// Room for a whole device state: with a 512-frame Fseq, a dump is about 29 KB.
const DUMP_CAPACITY: usize = 48 * 1024;

/// The patch as the engine last changed it by itself, on a MIDI program change. The audio thread
/// only copies bytes in; the editor and the project save parse them.
pub struct EngineDump {
    bytes: Mutex<Vec<u8>>,
    rev: AtomicU64,
}

impl Default for EngineDump {
    fn default() -> Self {
        Self {
            bytes: warm(Vec::with_capacity(DUMP_CAPACITY)),
            rev: AtomicU64::new(0),
        }
    }
}

impl EngineDump {
    /// Goes up each time the engine changes the patch.
    #[must_use]
    pub fn rev(&self) -> u64 {
        self.rev.load(Ordering::Acquire)
    }

    #[must_use]
    pub fn patch(&self) -> Option<Fs1rState> {
        let bytes = self.bytes.lock().ok()?.clone();
        Fs1rState::from_sysex_stream(&bytes)
    }

    /// Returns false, for another try later, if a reader has the lock.
    fn store(&self, state: &[u8]) -> bool {
        let Ok(mut bytes) = self.bytes.try_lock() else {
            return false;
        };
        bytes.clear();
        bytes.extend_from_slice(state);
        self.rev.fetch_add(1, Ordering::Release);
        true
    }
}

/// Shared state accessible from both the audio thread and GUI thread.
pub struct Shared {
    pub analyzer: AnalyzerRing,
    pub cmds: Mutex<Vec<EngineCmd>>,
    /// Commands the audio thread is done with, for another thread to free.
    done: Mutex<Vec<EngineCmd>>,
    pub engine_dump: Arc<EngineDump>,
    pub patch_snapshot: Mutex<Fs1rState>,
    pub patch_rev: AtomicU64,
    pub telemetry: Mutex<Telemetry>,
    pub inspect_part: AtomicI32,
    pub inspect_op: AtomicI32,
    pub active_voices: AtomicI32,
    pub rendering_channels: AtomicI32,
    pub realtime_x_milli: AtomicU32,
    pub rom_loaded: AtomicBool,
    pub fx_bypass: AtomicBool,
    pub auditioning: AtomicBool,
    /// AUDITION plays an octave lower, for a bass.
    pub audition_low: AtomicBool,
    pub midi_rx_count: AtomicU64,
    pub sysex_tx_count: AtomicU64,
}

const CMD_CAPACITY: usize = 256;

/// A mutex that the audio thread may lock. On macOS the first lock of each allocates, so it is done here.
fn warm<T>(value: T) -> Mutex<T> {
    let mutex = Mutex::new(value);
    drop(mutex.lock());
    mutex
}

impl Default for Shared {
    fn default() -> Self {
        Self::new()
    }
}

impl Shared {
    #[must_use]
    pub fn new() -> Self {
        Self {
            analyzer: AnalyzerRing::new(),
            cmds: warm(Vec::with_capacity(CMD_CAPACITY)),
            done: warm(Vec::with_capacity(CMD_CAPACITY)),
            engine_dump: Arc::default(),
            patch_snapshot: Mutex::new(Fs1rState::init_template(0)),
            patch_rev: AtomicU64::new(1),
            telemetry: warm(Telemetry::default()),
            inspect_part: AtomicI32::new(0),
            inspect_op: AtomicI32::new(0),
            active_voices: AtomicI32::new(0),
            rendering_channels: AtomicI32::new(0),
            realtime_x_milli: AtomicU32::new(0),
            rom_loaded: AtomicBool::new(false),
            fx_bypass: AtomicBool::new(false),
            auditioning: AtomicBool::new(false),
            audition_low: AtomicBool::new(false),
            midi_rx_count: AtomicU64::new(0),
            sysex_tx_count: AtomicU64::new(0),
        }
    }

    /// Queue a command. Not for the audio thread: it can wait, allocate and free.
    pub fn push_cmd(&self, cmd: EngineCmd) {
        if let Ok(mut done) = self.done.lock() {
            done.clear();
        }
        if let Ok(mut q) = self.cmds.lock() {
            q.push(cmd);
        }
    }

    pub fn send_sysex(&self, bytes: &[u8]) {
        self.sysex_tx_count.fetch_add(1, Ordering::Relaxed);
        if let Some(message) = ShortMidi::new(bytes) {
            self.push_cmd(EngineCmd::Midi(message));
        }
    }

    /// Play `state` from now on.
    pub fn push_state(&self, state: &Fs1rState) {
        self.push_cmd(EngineCmd::SetState(
            state.to_sysex_stream().into_boxed_slice(),
        ));
    }

    #[must_use]
    pub fn snapshot_patch(&self) -> Fs1rState {
        self.patch_snapshot
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn publish_patch(&self, state: Fs1rState) {
        if let Ok(mut g) = self.patch_snapshot.lock() {
            *g = state;
            self.patch_rev.fetch_add(1, Ordering::Release);
        }
    }
}

/// Audio-thread engine owning `FsvrDevice` directly. What it shares with the editor it only
/// `try_lock`s, and it leaves freeing memory to the other side.
pub struct Engine {
    dev: Patched,
    pub xmod: Renderer,
    dac: Dac,
    shared: Arc<Shared>,
    sample_rate: f64,
    telemetry_counter: usize,
    audition_timer: usize,
    audition_step: usize,
    audition_held: Option<u8>,
    rt_accum_audio_sec: f64,
    rt_accum_cpu_sec: f64,
    cmd_buf: Vec<EngineCmd>,
    dump_buf: Vec<u8>,
    /// Bytes of `dump_buf` still to hand over.
    dump_len: Option<usize>,
    patch_loads: u64,
}

impl Engine {
    #[must_use]
    pub fn new(shared: Arc<Shared>) -> Self {
        let mut dev = FsvrDevice::new();
        dev.set_sample_rate(48_000.0);
        dev.set_polyphony(64);
        dev.set_filter_poly32(true);
        dev.set_bend14(true);
        dev.set_cutoff_glide(true);
        let init = shared.snapshot_patch();
        dev.set_state(&init);
        let mut engine = Self {
            dev: Patched::from(dev),
            xmod: Renderer::default(),
            dac: Dac::new(48_000.0),
            shared,
            sample_rate: 48_000.0,
            telemetry_counter: 0,
            audition_timer: 0,
            audition_step: 0,
            audition_held: None,
            rt_accum_audio_sec: 0.0,
            rt_accum_cpu_sec: 0.0,
            cmd_buf: Vec::with_capacity(CMD_CAPACITY),
            dump_buf: vec![0; DUMP_CAPACITY],
            dump_len: None,
            patch_loads: 0,
        };
        engine.refresh_telemetry();
        engine
    }

    /// Not for the audio thread: the output stage's filter is made anew.
    pub fn set_sample_rate(&mut self, sr: f64) {
        let rate = sr.max(8_000.0);
        if rate != self.sample_rate {
            let on = self.dac.is_on();
            self.dac = Dac::new(rate);
            self.dac.start(on);
        }
        self.sample_rate = rate;
        self.dev.set_sample_rate(self.sample_rate);
        self.shared
            .analyzer
            .set_sample_rate(self.sample_rate as f32);
    }

    /// Load an EPROM image and the engine settings. Reads a file: not for the audio thread.
    pub fn setup(&mut self, settings: &UserSettings) {
        workbench::configure(&mut self.dev, settings);
        self.dac.start(settings.dac);
        if let Some(path) = &settings.eprom_path {
            let ok = self.dev.load_rom(path);
            self.shared.rom_loaded.store(ok, Ordering::Relaxed);
        }
    }

    /// Take the synth's place among the others. Allocates: not for the audio thread.
    ///
    /// Returns how long the plugin has to delay its input, so that its routes arrive on time.
    pub fn join(
        &mut self,
        seat: &Seat,
        studio: impl FnOnce() -> Studio,
        host_buffer: usize,
    ) -> Wait {
        let rate = self.sample_rate;
        self.xmod
            .join(&mut self.dev, seat, studio, rate, host_buffer)
    }

    pub fn send_midi_direct(&mut self, bytes: &[u8]) {
        self.shared.midi_rx_count.fetch_add(1, Ordering::Relaxed);
        self.dev.send_midi(bytes);
        self.xmod.midi(bytes);
        // With an EPROM, a program change replaces the patch inside the engine.
        if bytes.first().is_some_and(|b| b & 0xF0 == 0xC0) && self.dev.rom_loaded() {
            // Controllers write into the part's bytes. Put them at rest first, or the project would
            // save what the knobs add as part of the patch. The host's knobs are sent again after.
            for channel in 0..16 {
                self.dev.send_midi(&[0xB0 | channel, 121, 0]);
            }
            self.dump_len = self.dev.get_state_into(&mut self.dump_buf);
            self.patch_loads += 1;
        }
    }

    /// Goes up with every patch load, which puts the controllers back to their resting places.
    #[must_use]
    pub fn patch_loads(&self) -> u64 {
        self.patch_loads
    }

    pub fn all_notes_off(&mut self) {
        self.dev.all_notes_off();
        self.xmod.release_all();
        self.audition_held = None;
    }

    /// The patch as the engine has it. Allocates: not for the audio thread.
    #[must_use]
    pub fn state(&self) -> Fs1rState {
        self.dev.get_state()
    }

    /// Hand the engine's own patch change to the editor and the project.
    fn publish_dump(&mut self) {
        if let Some(n) = self.dump_len
            && self.shared.engine_dump.store(&self.dump_buf[..n])
        {
            self.dump_len = None;
        }
    }

    /// Update FX bypass directly from the audio thread without touching the command mutex.
    pub fn set_fx_bypass_direct(&mut self, on: bool) {
        self.dev.set_fx_bypass(on);
        self.shared.fx_bypass.store(on, Ordering::Relaxed);
    }

    pub fn drain_commands(&mut self) {
        {
            let Ok(mut q) = self.shared.cmds.try_lock() else {
                return;
            };
            if q.is_empty() {
                return;
            }
            // Swap rather than take, so both sides keep their buffer.
            std::mem::swap(&mut *q, &mut self.cmd_buf);
        }
        let mut cmds = std::mem::take(&mut self.cmd_buf);
        for cmd in &mut cmds {
            self.run(cmd);
        }
        // Freed by the next `push_cmd`. If that isn't possible, freeing here is still better than
        // running out of memory.
        if let Ok(mut done) = self.shared.done.try_lock()
            && done.len() + cmds.len() <= done.capacity()
        {
            done.append(&mut cmds);
        }
        cmds.clear();
        self.cmd_buf = cmds;
    }

    fn run(&mut self, cmd: &mut EngineCmd) {
        match cmd {
            EngineCmd::Midi(m) => self.dev.send_midi(m.as_slice()),
            EngineCmd::SetState(state) => {
                self.dev.set_state_bytes(state);
                self.patch_loads += 1;
                self.dump_len = None;
                self.refresh_telemetry();
            }
            EngineCmd::SwapDevice(dev) => {
                std::mem::swap(&mut *self.dev, dev);
                self.xmod.release_all();
                self.dev.set_sample_rate(self.sample_rate);
                self.shared
                    .rom_loaded
                    .store(self.dev.rom_loaded(), Ordering::Relaxed);
                self.audition_held = None;
                self.patch_loads += 1;
                self.refresh_telemetry();
            }
            EngineCmd::SetPolyphony(v) => self.dev.set_polyphony(*v),
            EngineCmd::SetFilterPoly32(on) => self.dev.set_filter_poly32(*on),
            EngineCmd::SetSpeed(s) => self.dev.set_speed(*s),
            EngineCmd::SetBend14(on) => self.dev.set_bend14(*on),
            EngineCmd::SetCutoffGlide(on) => self.dev.set_cutoff_glide(*on),
            EngineCmd::SetDac(on) => self.dac.set_on(*on),
            EngineCmd::SetFxBypass(on) => self.set_fx_bypass_direct(*on),
            EngineCmd::AllNotesOff => self.all_notes_off(),
            EngineCmd::Audition(on) => {
                self.shared.auditioning.store(*on, Ordering::Relaxed);
                if *on {
                    self.audition_timer = 0;
                    self.audition_step = 0;
                } else {
                    self.all_notes_off();
                }
            }
        }
    }

    /// Process a stereo block directly into `out_l` & `out_r`, updating the analyzer ring and telemetry.
    pub fn process_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        if n == 0 {
            return;
        }
        self.drain_commands();
        self.publish_dump();

        // Optional built-in audition arpeggio (C4 - E4 - G4 - B4 - D5), or from C3 for a bass
        if self.shared.auditioning.load(Ordering::Relaxed) {
            const RIFF: [u8; 8] = [60, 64, 67, 71, 74, 71, 67, 64];
            let step_len = (self.sample_rate * 0.28) as usize;
            if self.audition_timer == 0 {
                if let Some(prev) = self.audition_held.take() {
                    self.dev.send_note_off(0, prev);
                    self.xmod.midi(&[0x80, prev, 0]);
                }
                let low = self.shared.audition_low.load(Ordering::Relaxed);
                let note = RIFF[self.audition_step % RIFF.len()] - if low { 12 } else { 0 };
                self.dev.send_note_on(0, note, 106);
                self.xmod.midi(&[0x90, note, 106]);
                self.audition_held = Some(note);
                self.audition_step = self.audition_step.wrapping_add(1);
                self.audition_timer = step_len;
            }
            self.audition_timer = self.audition_timer.saturating_sub(n);
        }

        let t0 = Instant::now();
        self.xmod
            .render(&mut self.dev, [&mut out_l[..n], &mut out_r[..n]]);
        // Before the output stage, whose filter would hold on to them.
        for x in out_l[..n].iter_mut().chain(&mut out_r[..n]) {
            if !x.is_finite() {
                *x = 0.0;
            }
        }
        self.dac.process(&mut out_l[..n], &mut out_r[..n]);
        let cpu_s = t0.elapsed().as_secs_f64();

        for (l, r) in out_l[..n].iter().zip(&out_r[..n]) {
            self.shared.analyzer.push(*l, *r);
        }

        self.rt_accum_audio_sec += (n as f64) / self.sample_rate;
        self.rt_accum_cpu_sec += cpu_s;
        if self.rt_accum_audio_sec >= 0.25 {
            let rt_x = if self.rt_accum_cpu_sec > 1e-7 {
                (self.rt_accum_audio_sec / self.rt_accum_cpu_sec).min(999.0)
            } else {
                999.0
            };
            self.shared
                .realtime_x_milli
                .store((rt_x * 1000.0) as u32, Ordering::Relaxed);
            self.rt_accum_audio_sec = 0.0;
            self.rt_accum_cpu_sec = 0.0;
        }

        self.telemetry_counter += n;
        if self.telemetry_counter >= 1024 {
            self.telemetry_counter = 0;
            self.refresh_telemetry();
        }
    }

    fn refresh_telemetry(&mut self) {
        self.shared
            .active_voices
            .store(self.dev.active_voices(), Ordering::Relaxed);
        self.shared
            .rendering_channels
            .store(self.dev.rendering_channels(), Ordering::Relaxed);

        let Ok(mut t) = self.shared.telemetry.try_lock() else {
            return;
        };
        let (op_lv, pt_pk) = self.dev.levels();
        t.op_levels = op_lv;
        t.part_peaks = pt_pk;

        let part = self.shared.inspect_part.load(Ordering::Relaxed).clamp(0, 3) as usize;
        let op = self.shared.inspect_op.load(Ordering::Relaxed).clamp(0, 7) as usize;
        self.dev.operator_wave(part, op, &mut t.op_wave);
        t.op_wave_part = part;
        t.op_wave_idx = op;

        t.fseq_frames = self.dev.fseq_frames();
        t.fseq_pos = self.dev.fseq_position();
        t.fseq_part = self.dev.fseq_part();
    }
}
