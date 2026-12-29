// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Headless `rayon`-parallel real-synth batch render harness for IGFX training on **eight-rs**.
//!
//! Speaks `HARNESS_PROTOCOL_SPEC.md`:
//! - Reads NDJSON commands from `stdin`
//! - Renders real multi-probe stereo audio through `eight_core::FsvrDevice` across all CPU cores
//! - Emits 1 JSON response header line + raw little-endian interleaved `f32` stereo PCM to `stdout`
//! - Sends all diagnostics strictly to `stderr`

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

use eight_core::igfx_map::{
    IGFX_PARAM_COUNT, SLOTS, apply_igfx_params_scoped, extract_igfx_params, manifest_json,
};
use eight_core::patch::EpromCatalog;
use eight_core::{Fs1rState, FsvrDevice};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
struct ParamManifest {
    synth: String,
    polyphony: usize,
    #[serde(default = "default_sr")]
    sample_rate: u32,
    params: Vec<ManifestParam>,
}

const fn default_sr() -> u32 {
    48_000
}

#[derive(Debug, Deserialize)]
struct ManifestParam {
    randomize: bool,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum Command {
    RenderBatch {
        probes: Vec<String>,
        patches: Vec<PatchReq>,
    },
    Quit,
}

#[derive(Debug, Deserialize)]
struct PatchReq {
    id: usize,
    values: Vec<f32>,
}

#[derive(Debug, Serialize)]
struct ReadyMsg<'a> {
    ready: bool,
    synth: &'a str,
    sample_rate: u32,
    polyphony: usize,
    num_params: usize,
    seed_presets: usize,
}

#[derive(Debug, Serialize)]
struct BatchHeader {
    ok: bool,
    sample_rate: u32,
    channels: usize,
    probe_frames: BTreeMap<String, usize>,
    results: Vec<PatchResultMeta>,
}

#[derive(Debug, Serialize)]
struct PatchResultMeta {
    id: usize,
    ok: bool,
    wall_ms: f64,
    byte_len: usize,
}

/// Probe schedule matching `HARNESS_PROTOCOL_SPEC.md`.
struct ProbeSpec {
    notes: &'static [u8],
    velocity: u8,
    gate_sec: f32,
    tail_sec: f32,
}

fn probe_spec(name: &str) -> ProbeSpec {
    match name {
        "bass_note" => ProbeSpec {
            notes: &[36],
            velocity: 108,
            gate_sec: 0.60,
            tail_sec: 0.40,
        },
        "mid_hold" => ProbeSpec {
            notes: &[60],
            velocity: 100,
            gate_sec: 1.10,
            tail_sec: 0.60,
        },
        "perc_hit" => ProbeSpec {
            notes: &[48],
            velocity: 120,
            gate_sec: 0.06,
            tail_sec: 0.74,
        },
        "chord" => ProbeSpec {
            notes: &[57, 60, 64, 67],
            velocity: 92,
            gate_sec: 1.10,
            tail_sec: 0.60,
        },
        _ => ProbeSpec {
            notes: &[60],
            velocity: 100,
            gate_sec: 0.50,
            tail_sec: 0.30,
        },
    }
}

/// Per-worker real `FsvrDevice` instance (one per `rayon` thread).
struct SynthWorker {
    sample_rate: u32,
    dev: FsvrDevice,
    state: Fs1rState,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
}

impl SynthWorker {
    fn new(sample_rate: u32, polyphony: usize) -> Self {
        let mut dev = FsvrDevice::new();
        dev.set_sample_rate(f64::from(sample_rate));
        dev.set_polyphony(polyphony.clamp(1, 32) as i32);
        dev.set_speed(0);
        dev.set_fx_bypass(false);
        dev.set_gain(1.0);
        Self {
            sample_rate,
            dev,
            state: Fs1rState::blank(),
            buf_l: vec![0.0; 256],
            buf_r: vec![0.0; 256],
        }
    }

    fn load_patch(&mut self, values: &[f32]) {
        self.state = Fs1rState::blank();
        apply_igfx_params_scoped(&mut self.state, 0, values, 0);
    }

    fn reset_device_for_probe(&mut self) {
        self.dev.all_notes_off();
        self.dev.set_state(&self.state);
        // 50 ms settling pre-roll so envelopes & YSS236 FX buffers start from clean digital zero
        let settle_frames = ((self.sample_rate as f32) * 0.050).round() as usize;
        let mut rem = settle_frames;
        while rem > 0 {
            let chunk = rem.min(self.buf_l.len());
            self.dev
                .process(&mut self.buf_l[..chunk], &mut self.buf_r[..chunk]);
            rem -= chunk;
        }
    }

    fn render_frames(&mut self, mut frames: usize, out_interleaved: &mut Vec<f32>) {
        while frames > 0 {
            let chunk = frames.min(self.buf_l.len());
            self.dev
                .process(&mut self.buf_l[..chunk], &mut self.buf_r[..chunk]);
            for i in 0..chunk {
                out_interleaved.push(self.buf_l[i]);
                out_interleaved.push(self.buf_r[i]);
            }
            frames -= chunk;
        }
    }

    fn render_probe(&mut self, probe_name: &str, out_interleaved: &mut Vec<f32>) {
        self.reset_device_for_probe();
        let spec = probe_spec(probe_name);
        let sr = self.sample_rate as f32;
        let gate_frames = (spec.gate_sec * sr).round() as usize;
        let tail_frames = (spec.tail_sec * sr).round() as usize;

        for &note in spec.notes {
            self.dev.send_note_on(0, note, spec.velocity);
        }
        self.render_frames(gate_frames, out_interleaved);
        for &note in spec.notes {
            self.dev.send_note_off(0, note);
        }
        self.render_frames(tail_frames, out_interleaved);
    }
}

#[derive(Debug, Serialize)]
struct EpromDumpEntry {
    kind: &'static str,
    index: usize,
    name: String,
    slot: String,
    category: String,
    values: Vec<f32>,
}

fn dump_eprom_presets(eprom_path: &std::path::Path, out_path: &std::path::Path) {
    let raw = std::fs::read(eprom_path)
        .unwrap_or_else(|e| panic!("failed to read EPROM {}: {e}", eprom_path.display()));
    let catalog = EpromCatalog::from_bytes(raw).expect("invalid 2 MB FS1R v1.20 EPROM");

    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(48_000.0);
    dev.set_polyphony(32);
    assert!(
        dev.load_rom(eprom_path),
        "FSVR failed to load EPROM {}",
        eprom_path.display()
    );

    let mut entries = Vec::with_capacity(catalog.voices.len() + catalog.perfs.len());

    // 1. All 1,408 EPROM Voices (Native FS1R + DX7) loaded into a clean init state on Part 1
    for (idx, meta) in catalog.voices.iter().enumerate() {
        let blank = Fs1rState::blank();
        dev.set_state(&blank);
        if dev.load_rom_voice(0, idx as i32) {
            let st = dev.get_state();
            let values = extract_igfx_params(&st, 0);
            entries.push(EpromDumpEntry {
                kind: "voice",
                index: idx,
                name: meta.name.clone(),
                slot: meta.slot.clone(),
                category: meta.category.clone(),
                values,
            });
        }
    }

    // 2. All 384 EPROM Performances (Part 1 with full performance FX/EQ)
    for (idx, meta) in catalog.perfs.iter().enumerate() {
        if dev.load_rom_performance(idx as i32) {
            let st = dev.get_state();
            let values = extract_igfx_params(&st, 0);
            entries.push(EpromDumpEntry {
                kind: "performance",
                index: idx,
                name: meta.name.clone(),
                slot: meta.slot.clone(),
                category: meta.category.clone(),
                values,
            });
        }
    }

    let json = serde_json::to_string(&entries).expect("serialize eprom dump");
    std::fs::write(out_path, json)
        .unwrap_or_else(|e| panic!("failed to write {}: {e}", out_path.display()));
    eprintln!(
        "[igfx_harness] Dumped {} EPROM presets ({} voices + {} performances) to {}",
        entries.len(),
        catalog.voices.len(),
        catalog.perfs.len(),
        out_path.display()
    );
}

/// Preset values (f32) of patches stored as 400 performance and 608 voice bytes each.
fn encode_states(states: &str, out: &str) {
    let mut values = Vec::new();
    let states = std::fs::read(states).expect("read the states");
    for bytes in states.as_chunks::<1008>().0 {
        let mut state = Fs1rState::blank();
        state.perf.copy_from_slice(&bytes[..400]);
        state.voices[0].copy_from_slice(&bytes[400..]);
        for value in extract_igfx_params(&state, 0) {
            values.extend_from_slice(&value.to_le_bytes());
        }
    }
    std::fs::write(out, values).expect("write the values");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut manifest_path = PathBuf::from("igfx/param_manifest.json");
    let mut sample_rate_override: Option<u32> = None;
    let mut threads: usize = 0;
    let mut dump_eprom_args: Option<(PathBuf, PathBuf)> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--dump-eprom" if i + 2 < args.len() => {
                dump_eprom_args = Some((PathBuf::from(&args[i + 1]), PathBuf::from(&args[i + 2])));
                i += 3;
            }
            "--write-manifest" if i + 1 < args.len() => {
                std::fs::write(&args[i + 1], manifest_json()).expect("write the manifest");
                println!("{} parameters", SLOTS.len());
                return;
            }
            "--encode" if i + 2 < args.len() => {
                encode_states(&args[i + 1], &args[i + 2]);
                return;
            }
            "--manifest" if i + 1 < args.len() => {
                manifest_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--sample-rate" if i + 1 < args.len() => {
                sample_rate_override = args[i + 1].parse().ok();
                i += 2;
            }
            "--firmware" if i + 1 < args.len() => {
                // eight-rs renders algorithmically with zero BYO EPROM required
                i += 2;
            }
            "--threads" if i + 1 < args.len() => {
                threads = args[i + 1].parse().unwrap_or(0);
                i += 2;
            }
            _ => i += 1,
        }
    }

    if let Some((eprom_path, out_path)) = dump_eprom_args {
        dump_eprom_presets(&eprom_path, &out_path);
        return;
    }

    if threads > 0 {
        let _ = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build_global();
    }

    let manifest_raw = std::fs::read_to_string(&manifest_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", manifest_path.display()));
    let manifest: ParamManifest =
        serde_json::from_str(&manifest_raw).expect("invalid param_manifest.json");
    let active_count = manifest.params.iter().filter(|p| p.randomize).count();
    assert_eq!(
        active_count, IGFX_PARAM_COUNT,
        "manifest active param count ({active_count}) must match eight_core::igfx_map::IGFX_PARAM_COUNT ({IGFX_PARAM_COUNT})"
    );

    let sr = sample_rate_override.unwrap_or(manifest.sample_rate);
    let polyphony = manifest.polyphony.max(1);

    // Boot-check once before signaling ready
    let _smoke = SynthWorker::new(sr, polyphony);
    eprintln!(
        "[igfx_harness] eight-rs FSVR ready (SIMD: {}, sr={sr}, poly={polyphony}, params={active_count})",
        FsvrDevice::simd_name()
    );

    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let ready = ReadyMsg {
        ready: true,
        synth: &manifest.synth,
        sample_rate: sr,
        polyphony,
        num_params: active_count,
        seed_presets: Fs1rState::INIT_TEMPLATE_COUNT,
    };
    writeln!(out, "{}", serde_json::to_string(&ready).unwrap()).unwrap();
    out.flush().unwrap();

    let stdin = io::stdin();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) if !l.trim().is_empty() => l,
            Ok(_) => continue,
            Err(_) => break,
        };
        let cmd: Command = match serde_json::from_str(&line) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[igfx_harness] bad command JSON: {e}");
                continue;
            }
        };
        match cmd {
            Command::Quit => break,
            Command::RenderBatch { probes, patches } => {
                let mut probe_frames = BTreeMap::new();
                for p in &probes {
                    let s = probe_spec(p);
                    let f = ((s.gate_sec + s.tail_sec) * (sr as f32)).round() as usize;
                    probe_frames.insert(p.clone(), f);
                }

                let rendered: Vec<(PatchResultMeta, Vec<f32>)> = patches
                    .par_iter()
                    .map_init(
                        || SynthWorker::new(sr, polyphony),
                        |worker, patch| {
                            let t0 = Instant::now();
                            let total_frames: usize = probe_frames.values().sum();
                            let mut pcm = Vec::with_capacity(total_frames * 2);
                            worker.load_patch(&patch.values);
                            for p in &probes {
                                worker.render_probe(p, &mut pcm);
                            }
                            let meta = PatchResultMeta {
                                id: patch.id,
                                ok: true,
                                wall_ms: t0.elapsed().as_secs_f64() * 1000.0,
                                byte_len: pcm.len() * 4,
                            };
                            (meta, pcm)
                        },
                    )
                    .collect();

                let header = BatchHeader {
                    ok: true,
                    sample_rate: sr,
                    channels: 2,
                    probe_frames,
                    results: rendered
                        .iter()
                        .map(|(m, _)| PatchResultMeta {
                            id: m.id,
                            ok: m.ok,
                            wall_ms: m.wall_ms,
                            byte_len: m.byte_len,
                        })
                        .collect(),
                };
                writeln!(out, "{}", serde_json::to_string(&header).unwrap()).unwrap();
                for (_, pcm) in &rendered {
                    for &s in pcm {
                        out.write_all(&s.to_le_bytes()).unwrap();
                    }
                }
                out.flush().unwrap();
            }
        }
    }
}
