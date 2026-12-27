// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Real-time audio engine wrapper around `eight_core::FsvrDevice`, lock-free `AnalyzerRing`,
//! MIDI/SysEx command bridge, and live telemetry/meter snapshots for the `zerosize-ui` editor.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eight_core::patch::EpromCatalog;
use eight_core::{Fs1rState, FsvrDevice};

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

/// Commands queued from the UI thread to the audio/FSVR engine.
#[derive(Clone, Debug)]
pub enum EngineCmd {
    Midi(Vec<u8>),
    SetState(Box<Fs1rState>),
    LoadTemplate(usize),
    LoadRom(PathBuf),
    LoadRomPerf(i32),
    LoadRomVoice { part: i32, index: i32 },
    LoadRomFseq(i32),
    LoadSyx { data: Vec<u8>, pick: i32, part: i32 },
    SetPolyphony(i32),
    SetFilterPoly32(bool),
    SetSpeed(i32),
    SetBend14(bool),
    SetCutoffGlide(bool),
    SetFxBypass(bool),
    AllNotesOff,
    Audition(bool),
}

/// Live visual telemetry published by the engine for the GUI.
#[derive(Clone, Debug)]
pub struct Telemetry {
    pub op_levels: [[[f32; 8]; 2]; 4],
    pub part_peaks: [f32; 4],
    pub op_wave: [f32; 128],
    pub op_wave_part: usize,
    pub op_wave_idx: usize,
    pub fseq_name: String,
    pub fseq_frames: i32,
    pub fseq_pos: i32,
    pub fseq_part: i32,
    pub fseq_preview: Vec<[u8; 50]>,
    pub rom_status: String,
    pub eprom_catalog: Option<Arc<EpromCatalog>>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            op_levels: [[[-200.0; 8]; 2]; 4],
            part_peaks: [0.0; 4],
            op_wave: [0.0; 128],
            op_wave_part: 0,
            op_wave_idx: 0,
            fseq_name: String::new(),
            fseq_frames: 0,
            fseq_pos: 0,
            fseq_part: -1,
            fseq_preview: Vec::new(),
            rom_status: "NO EPROM LOADED (ALGORITHMIC INIT MODE)".to_owned(),
            eprom_catalog: None,
        }
    }
}

/// Shared state accessible from both the audio thread and GUI thread.
pub struct Shared {
    pub analyzer: AnalyzerRing,
    pub cmds: Mutex<Vec<EngineCmd>>,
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
    pub midi_rx_count: AtomicU64,
    pub sysex_tx_count: AtomicU64,
    pub current_template: AtomicI32,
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
            cmds: Mutex::new(Vec::with_capacity(64)),
            patch_snapshot: Mutex::new(Fs1rState::init_template(0)),
            patch_rev: AtomicU64::new(1),
            telemetry: Mutex::new(Telemetry::default()),
            inspect_part: AtomicI32::new(0),
            inspect_op: AtomicI32::new(0),
            active_voices: AtomicI32::new(0),
            rendering_channels: AtomicI32::new(0),
            realtime_x_milli: AtomicU32::new(0),
            rom_loaded: AtomicBool::new(false),
            fx_bypass: AtomicBool::new(false),
            auditioning: AtomicBool::new(false),
            midi_rx_count: AtomicU64::new(0),
            sysex_tx_count: AtomicU64::new(0),
            current_template: AtomicI32::new(0),
        }
    }

    pub fn push_cmd(&self, cmd: EngineCmd) {
        if let Ok(mut q) = self.cmds.lock() {
            q.push(cmd);
        }
    }

    pub fn send_sysex(&self, bytes: &[u8]) {
        self.sysex_tx_count.fetch_add(1, Ordering::Relaxed);
        self.push_cmd(EngineCmd::Midi(bytes.to_vec()));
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

/// Audio-thread engine owning `FsvrDevice` directly (zero locks on DSP path).
pub struct Engine {
    dev: FsvrDevice,
    shared: Arc<Shared>,
    sample_rate: f64,
    telemetry_counter: usize,
    audition_timer: usize,
    audition_step: usize,
    audition_held: Option<u8>,
    rt_accum_audio_sec: f64,
    rt_accum_cpu_sec: f64,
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
            dev,
            shared,
            sample_rate: 48_000.0,
            telemetry_counter: 0,
            audition_timer: 0,
            audition_step: 0,
            audition_held: None,
            rt_accum_audio_sec: 0.0,
            rt_accum_cpu_sec: 0.0,
        };
        engine.refresh_telemetry(true);
        engine
    }

    pub fn set_sample_rate(&mut self, sr: f64) {
        self.sample_rate = sr.max(8_000.0);
        self.dev.set_sample_rate(self.sample_rate);
        self.shared
            .analyzer
            .set_sample_rate(self.sample_rate as f32);
    }

    pub fn send_midi_direct(&mut self, bytes: &[u8]) {
        self.shared.midi_rx_count.fetch_add(1, Ordering::Relaxed);
        self.dev.send_midi(bytes);
    }

    /// Update FX bypass directly from the audio thread without touching the command mutex.
    pub fn set_fx_bypass_direct(&mut self, on: bool) {
        self.dev.set_fx_bypass(on);
        self.shared.fx_bypass.store(on, Ordering::Relaxed);
    }

    pub fn drain_commands(&mut self) {
        let cmds: Vec<EngineCmd> = {
            let Ok(mut q) = self.shared.cmds.try_lock() else {
                return;
            };
            if q.is_empty() {
                return;
            }
            std::mem::take(&mut *q)
        };
        let mut sync_state = false;
        for cmd in cmds {
            match cmd {
                EngineCmd::Midi(b) => {
                    self.dev.send_midi(&b);
                }
                EngineCmd::SetState(st) => {
                    self.dev.set_state(&st);
                    self.shared.publish_patch(self.dev.get_state());
                    sync_state = true;
                }
                EngineCmd::LoadTemplate(idx) => {
                    let st = Fs1rState::init_template(idx);
                    self.dev.all_notes_off();
                    self.dev.set_state(&st);
                    self.shared
                        .current_template
                        .store(idx as i32, Ordering::Relaxed);
                    self.shared.publish_patch(self.dev.get_state());
                    sync_state = true;
                }
                EngineCmd::LoadRom(path) => {
                    let ok = self.dev.load_rom(&path);
                    self.shared.rom_loaded.store(ok, Ordering::Relaxed);
                    let catalog = if ok {
                        EpromCatalog::from_file(&path).map(Arc::new)
                    } else {
                        None
                    };
                    if let Ok(mut t) = self.shared.telemetry.lock() {
                        t.eprom_catalog = catalog;
                        t.rom_status = if ok {
                            "EPROM LOADED · 384 PERF · 1408 VOICES · 90 FSEQ".to_owned()
                        } else {
                            format!("FAILED TO LOAD EPROM: {}", path.display())
                        };
                    }
                    sync_state = true;
                }
                EngineCmd::LoadRomPerf(idx) => {
                    if self.dev.load_rom_performance(idx) {
                        self.shared.publish_patch(self.dev.get_state());
                        sync_state = true;
                    }
                }
                EngineCmd::LoadRomVoice { part, index } => {
                    if self.dev.load_rom_voice(part, index) {
                        let mut st = self.dev.get_state();
                        if part == 0 {
                            let vname = st.voice_name(0);
                            if !vname.is_empty() {
                                st.set_perf_name(&vname);
                                self.dev.set_state(&st);
                            }
                        }
                        self.shared.publish_patch(st);
                        sync_state = true;
                    }
                }
                EngineCmd::LoadRomFseq(num) => {
                    if self.dev.load_rom_fseq(num) {
                        self.shared.publish_patch(self.dev.get_state());
                        sync_state = true;
                    }
                }
                EngineCmd::LoadSyx { data, pick, part } => {
                    if self.dev.load_syx(&data, pick, part) {
                        self.shared.publish_patch(self.dev.get_state());
                        sync_state = true;
                    }
                }
                EngineCmd::SetPolyphony(v) => self.dev.set_polyphony(v),
                EngineCmd::SetFilterPoly32(on) => self.dev.set_filter_poly32(on),
                EngineCmd::SetSpeed(s) => self.dev.set_speed(s),
                EngineCmd::SetBend14(on) => self.dev.set_bend14(on),
                EngineCmd::SetCutoffGlide(on) => self.dev.set_cutoff_glide(on),
                EngineCmd::SetFxBypass(on) => {
                    self.dev.set_fx_bypass(on);
                    self.shared.fx_bypass.store(on, Ordering::Relaxed);
                }
                EngineCmd::AllNotesOff => {
                    self.dev.all_notes_off();
                    self.audition_held = None;
                }
                EngineCmd::Audition(on) => {
                    self.shared.auditioning.store(on, Ordering::Relaxed);
                    if on {
                        self.audition_timer = 0;
                        self.audition_step = 0;
                    } else {
                        if let Some(n) = self.audition_held.take() {
                            self.dev.send_note_off(0, n);
                        }
                        self.dev.all_notes_off();
                    }
                }
            }
        }
        if sync_state {
            self.refresh_telemetry(true);
        }
    }

    /// Process a stereo block directly into `out_l` & `out_r`, updating the analyzer ring and telemetry.
    pub fn process_block(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        if n == 0 {
            return;
        }
        self.drain_commands();

        // Optional built-in audition arpeggio (C4 - E4 - G4 - B4 - D5)
        if self.shared.auditioning.load(Ordering::Relaxed) {
            const RIFF: [u8; 8] = [60, 64, 67, 71, 74, 71, 67, 64];
            let step_len = (self.sample_rate * 0.28) as usize;
            if self.audition_timer == 0 {
                if let Some(prev) = self.audition_held.take() {
                    self.dev.send_note_off(0, prev);
                }
                let note = RIFF[self.audition_step % RIFF.len()];
                self.dev.send_note_on(0, note, 106);
                self.audition_held = Some(note);
                self.audition_step = self.audition_step.wrapping_add(1);
                self.audition_timer = step_len;
            }
            self.audition_timer = self.audition_timer.saturating_sub(n);
        }

        let t0 = Instant::now();
        self.dev.process(&mut out_l[..n], &mut out_r[..n]);
        let cpu_s = t0.elapsed().as_secs_f64();

        for (l, r) in out_l[..n].iter_mut().zip(&mut out_r[..n]) {
            if !l.is_finite() {
                *l = 0.0;
            }
            if !r.is_finite() {
                *r = 0.0;
            }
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
            self.refresh_telemetry(false);
        }
    }

    fn refresh_telemetry(&mut self, force_fseq: bool) {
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

        let frames = self.dev.fseq_frames();
        t.fseq_frames = frames;
        t.fseq_pos = self.dev.fseq_position();
        t.fseq_part = self.dev.fseq_part();
        if force_fseq || t.fseq_preview.len() != (frames.clamp(0, 512) as usize) {
            t.fseq_name = self.dev.fseq_name();
            t.fseq_preview.clear();
            let count = frames.clamp(0, 512) as usize;
            for step in 0..count {
                if let Some(f) = self.dev.fseq_frame(step as i32) {
                    t.fseq_preview.push(f);
                }
            }
        }
    }
}
