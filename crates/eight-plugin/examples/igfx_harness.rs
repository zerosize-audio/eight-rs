// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Plays patches on the real engine for the randomizer's training: see `zerosize_randomize::harness`.
//!
//! Two more options, which write a file and end: `--dump-eprom EPROM FILE`, and `--encode STATES FILE`.

use std::path::Path;

use eight_core::igfx_map::{apply_igfx_params_scoped, extract_igfx_params, manifest_json};
use eight_core::patch::EpromCatalog;
use eight_core::{Fs1rState, FsvrDevice};
use eight_plugin::igfx::harness::{Player, run};
use serde::Serialize;

/// A new device for every note: one that has played keeps things a new patch doesn't reset.
struct Engine {
    sample_rate: u32,
    dev: FsvrDevice,
}

fn device(sample_rate: u32) -> FsvrDevice {
    let mut dev = FsvrDevice::new();
    dev.set_sample_rate(f64::from(sample_rate));
    dev.set_polyphony(32);
    dev.set_speed(0);
    dev.set_fx_bypass(false);
    dev.set_gain(1.0);
    dev
}

impl Player for Engine {
    fn new(sample_rate: u32) -> Self {
        let dev = device(sample_rate);
        Self { sample_rate, dev }
    }

    fn load(&mut self, values: &[f32]) {
        let mut state = Fs1rState::blank();
        apply_igfx_params_scoped(&mut state, 0, values, 0);
        self.dev = device(self.sample_rate);
        self.dev.set_state(&state);
        // Envelopes and effects start from silence.
        let settle = self.sample_rate as usize / 20;
        let (mut l, mut r) = (vec![0.0; settle], vec![0.0; settle]);
        for (l, r) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            self.dev.process(l, r);
        }
    }

    fn note_on(&mut self, note: u8, velocity: u8) {
        self.dev.send_note_on(0, note, velocity);
    }

    fn note_off(&mut self, note: u8) {
        self.dev.send_note_off(0, note);
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.dev.process(left, right);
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

fn dump_eprom_presets(eprom_path: &Path, out_path: &Path) {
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--dump-eprom", eprom, out] => dump_eprom_presets(Path::new(eprom), Path::new(out)),
        ["--encode", states, out] => encode_states(states, out),
        _ => return run::<Engine>(&manifest_json(), Vec::new),
    }
    Ok(())
}
