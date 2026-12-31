// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! What the editor shows, what the project saves and what the engine plays have to be one patch.

use std::path::PathBuf;
use std::sync::Arc;

use eight_core::patch::EpromCatalog;
use eight_core::patch_file::FileEntry;
use eight_core::sysex::{CTRL_DESTS, bulk_dump};
use eight_core::{Fs1rState, FsvrDevice, PatchFile};
use eight_plugin::editor::EditorUi;
use eight_plugin::engine::{Engine, Shared};
use eight_plugin::params::EightParams;
use eight_plugin::workbench::{Loaded, Workbench};

struct Rig {
    ed: EditorUi,
    engine: Engine,
    params: Arc<EightParams>,
}

impl Rig {
    fn new() -> Self {
        let params = Arc::new(EightParams::default());
        let shared = Arc::new(Shared::new());
        params
            .persisted_sysex
            .follow(Arc::clone(&shared.engine_dump));
        let engine = Engine::new(Arc::clone(&shared));
        let mut ed = EditorUi::new(shared, Arc::clone(&params));
        ed.settings.eprom_path = None;
        Self { ed, engine, params }
    }

    fn settle(&mut self) {
        self.engine.process_block(&mut [0.0; 64], &mut [0.0; 64]);
        self.ed.poll_background();
    }

    fn assert_in_sync(&self) {
        assert_eq!(self.engine.state(), self.ed.patch, "engine and editor");
        assert_eq!(
            self.params.load_patch().as_ref(),
            Some(&self.ed.patch),
            "project and editor"
        );
    }
}

fn play(dev: &mut FsvrDevice) -> Vec<f32> {
    dev.send_note_on(0, 60, 108);
    let (mut l, mut r) = (vec![0.0; 12_000], vec![0.0; 12_000]);
    dev.process(&mut l, &mut r);
    l.append(&mut r);
    l
}

/// How far a controller moves the sound of `patch`.
fn effect_of_cc(patch: &Fs1rState, cc: u8, value: u8) -> f32 {
    let [mut plain, mut moved] = [FsvrDevice::new(), FsvrDevice::new()];
    plain.set_state(patch);
    moved.set_state(patch);
    moved.send_cc(0, cc, value);
    play(&mut plain)
        .iter()
        .zip(play(&mut moved))
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

fn fseq(name: &str) -> Vec<u8> {
    let mut raw = vec![0u8; 32 + 128 * 50];
    raw[..8].copy_from_slice(name.as_bytes());
    raw[0x1F] = 127; // last step
    raw[0x13] = 100; // loop end
    raw
}

/// A made-up EPROM image: our own Init patches under made-up names.
fn test_rom() -> Vec<u8> {
    let mut rom = vec![0u8; EpromCatalog::EPROM_LEN];
    for i in 0..384 {
        let mut patch = Fs1rState::init_template(i);
        patch.set_perf_name(&format!("Perf {i}"));
        patch.set_part(0, 0x01, 2); // bank PrA
        patch.set_part(0, 0x02, (i % 8) as u8);
        rom[0x00_A000 + i * 400..][..400].copy_from_slice(&patch.perf);
    }
    for i in 0..256 {
        let mut patch = Fs1rState::init_template(i);
        patch.set_voice_name(0, &format!("Voice {i}"));
        rom[0x05_C280 + i * 608..][..608].copy_from_slice(&patch.voices[0]);
    }
    for i in 10..90 {
        let raw = fseq(&format!("Fseq {i:3}"));
        rom[0x08_3000 + (i - 10) * 6432..][..6432].copy_from_slice(&raw);
    }
    rom
}

struct RomFile(PathBuf);

impl RomFile {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!("eight-rs-{tag}-{}.bin", std::process::id()));
        std::fs::write(&path, test_rom()).unwrap();
        Self(path)
    }
}

impl Drop for RomFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Load patch `index` of a file into `patch`, a voice into `part`.
fn load(patch: &mut Fs1rState, data: &[u8], index: usize, part: usize) -> Option<Loaded> {
    let file = PatchFile::read(data);
    Workbench::new().file_entry(patch, &file, file.entries[index], part)
}

const COMPLETE: Option<Loaded> = Some(Loaded { incomplete: false });
const INCOMPLETE: Option<Loaded> = Some(Loaded { incomplete: true });

/// A DX7 bank of 32 voices, named `DX 01` to `DX 32`, with their numbers as output levels.
fn dx7_bank() -> Vec<u8> {
    let mut data = Vec::new();
    for v in 1..=32u8 {
        let mut record = [0u8; 128];
        for op in 0..6 {
            let op = &mut record[op * 17..][..17];
            op[..8].copy_from_slice(&[99, 99, 99, 99, 99, 99, 99, 0]);
            op[14] = 60 + v; // output level
            op[15] = 1 << 1; // coarse 1
        }
        record[102..110].copy_from_slice(&[99, 99, 99, 99, 50, 50, 50, 50]);
        record[110] = 31; // algorithm 32: six carriers
        record[117] = 24; // transpose
        record[118..].copy_from_slice(format!("DX {v:02}     ").as_bytes());
        data.extend(record);
    }
    let sum = data.iter().fold(0u8, |s, b| s.wrapping_add(*b));
    let mut out = vec![0xF0, 0x43, 0, 9, 0x20, 0];
    out.extend(data);
    out.extend([sum.wrapping_neg() & 0x7F, 0xF7]);
    out
}

#[test]
fn export_and_import_bring_the_whole_patch_back() {
    for idx in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let mut patch = Fs1rState::init_template(idx);
        patch.set_voice_name(3, "Fourth");
        patch.fseq_raw = Some(fseq("MINE    "));
        let data = patch.to_sysex_stream();
        assert_eq!(PatchFile::read(&data).entries, [FileEntry::Performance(0)]);
        let mut got = Fs1rState::init_template(idx + 1);
        assert_eq!(load(&mut got, &data, 0, 0), COMPLETE);
        assert_eq!(got, patch, "{}", Fs1rState::init_template_name(idx));
    }
}

#[test]
fn the_edit_buffer_loads_whole_with_its_voices_first() {
    let mut patch = Fs1rState::init_template(3);
    patch.set_voice_name(2, "Third");
    let mut data = Vec::new();
    for (part, voice) in (0x40..).zip(&patch.voices) {
        data.extend(bulk_dump(part, 0, 0, voice));
    }
    data.extend(bulk_dump(0x10, 0, 0, &patch.perf));
    assert_eq!(PatchFile::read(&data).entries, [FileEntry::Performance(0)]);
    let mut got = Fs1rState::init_template(1);
    assert!(load(&mut got, &data, 0, 0).is_some());
    assert_eq!((got.perf, got.voices), (patch.perf, patch.voices));
}

#[test]
fn every_voice_of_a_bank_goes_into_the_active_part() {
    let voices = [2, 3, 4].map(|i| {
        let mut patch = Fs1rState::init_template(i);
        patch.set_voice_name(0, &format!("Voice {i}"));
        patch.voices[0]
    });
    // From the internal bank, and as the edit buffer's voice of part 1.
    for address in [0x51, 0x40] {
        let bank: Vec<u8> = (0u8..)
            .zip(&voices)
            .flat_map(|(i, v)| bulk_dump(address, 0, i, v))
            .collect();
        let mut rig = Rig::new();
        rig.ed.active_part = 1;
        let first_part = rig.ed.patch.voices[0];
        rig.ed.import_syx("bank.syx", &bank);
        assert_eq!(rig.ed.patch.voices[1], voices[0], "the first one loads");
        assert_eq!(
            rig.ed.status_msg.as_deref(),
            Some("ALL 3 PATCHES OF bank.syx ARE LISTED · CLICK ONE TO LOAD IT · NOW: Voice 2")
        );
        for i in [2, 1, 0] {
            assert!(rig.ed.load_file_entry(i));
            rig.settle();
            rig.assert_in_sync();
            assert_eq!(rig.ed.patch.voices[1], voices[i]);
            assert_eq!(rig.ed.patch.voices[0], first_part);
            assert_eq!(rig.ed.file.as_ref().unwrap().loaded, Some(i));
            let told = format!("LOADED Voice {} · PATCH {} OF 3 IN bank.syx", i + 2, i + 1);
            assert_eq!(rig.ed.status_msg, Some(told));
        }
        assert!(!rig.ed.load_file_entry(3));
        rig.ed.undo();
        assert_eq!(rig.ed.patch.voices[1], voices[1]);
    }
}

#[test]
fn a_dx7_bank_has_32_voices_that_sound() {
    let bank = dx7_bank();
    let mut damaged = bank.clone();
    let end = damaged.len() - 2;
    damaged[end] ^= 0x11; // the checksum
    // Whole, with a bad checksum, and as bare data.
    for data in [&bank[..], &damaged, &bank[6..end]] {
        let file = PatchFile::read(data);
        assert_eq!(file.entries.len(), 32);
        assert_eq!(file.item(file.entries[31]).name, "DX 32");
        assert_eq!(file.item(file.entries[31]).number, Some(31));
    }
    let mut rig = Rig::new();
    rig.ed.import_syx("rom1a.syx", &bank);
    let mut seen = Vec::new();
    for i in 0..32 {
        assert!(rig.ed.load_file_entry(i));
        rig.settle();
        rig.assert_in_sync();
        let patch = &rig.ed.patch;
        let name = format!("DX {:02}", i + 1);
        assert_eq!(
            (patch.voice_name(0), patch.perf_name()),
            (name.clone(), name)
        );
        assert!(!seen.contains(&patch.voices[0]), "voice {i} is its own");
        seen.push(patch.voices[0]);
    }
    let mut dev = FsvrDevice::new();
    dev.set_state(&rig.ed.patch);
    assert!(play(&mut dev).iter().any(|s| s.abs() > 0.01));
}

#[test]
fn a_dx7ii_performance_plays_its_voices_from_the_bank() {
    let mut record = [0u8; 51];
    record[0] = 1; // dual
    record[1] = 4; // voice A
    record[2] = 9; // voice B
    (record[13], record[14]) = (24, 24); // no note shift
    (record[15], record[16]) = (50, 99); // balance and volume
    record[31..].copy_from_slice(b"STACKED             ");
    let body = [&b"LM  8973PE"[..], &record].concat();
    let sum = body.iter().fold(0u8, |s, b| s.wrapping_add(*b));
    let mut data = dx7_bank();
    data.extend([0xF0, 0x43, 0, 0x7E, 0, body.len() as u8]);
    data.extend(&body);
    data.extend([sum.wrapping_neg() & 0x7F, 0xF7]);

    let file = PatchFile::read(&data);
    assert_eq!(file.entries.len(), 33, "the performance and all 32 voices");
    let mut patch = Fs1rState::init_template(1);
    assert_eq!(load(&mut patch, &data, 0, 0), COMPLETE);
    assert_eq!(patch.perf_name(), "STACKED");
    assert_eq!([0, 1].map(|p| patch.voice_name(p)), ["DX 05", "DX 10"]);
}

#[test]
fn a_performance_of_a_bank_finds_its_voices_and_fseq_in_the_file() {
    let voices = [5, 6].map(|i| Fs1rState::init_template(i).voices[0]);
    let mut perfs = [0, 1].map(Fs1rState::init_template);
    for (i, perf) in (0u8..).zip(&mut perfs) {
        for part in 0..4 {
            perf.set_part(part, 0x01, 0);
        }
        perf.set_part(2, 0x01, 1); // internal
        perf.set_part(2, 0x02, 40 + i);
        perf.set_part(2, 0x04, 0x10);
        perf.set_perf_name(&format!("Perf {i}"));
    }
    perfs[1].set_perf_c(0x15, 1);
    perfs[1].set_perf_c(0x16, 0);
    perfs[1].set_perf_c(0x17, 3);
    let data = [
        bulk_dump(0x11, 0, 0, &perfs[0].perf),
        bulk_dump(0x11, 0, 1, &perfs[1].perf),
        bulk_dump(0x51, 0, 41, &voices[1]),
        bulk_dump(0x51, 0, 40, &voices[0]),
        bulk_dump(0x61, 0, 3, &fseq("SPEAKS  ")),
    ]
    .concat();
    let file = PatchFile::read(&data);
    assert_eq!(
        file.entries,
        [
            FileEntry::Performance(0),
            FileEntry::Performance(1),
            FileEntry::Voice(0),
            FileEntry::Voice(1),
            FileEntry::Fseq(0)
        ]
    );
    // The second one first: its Fseq must not stay for the first.
    let mut patch = Fs1rState::init_template(7);
    assert_eq!(load(&mut patch, &data, 1, 0), COMPLETE);
    assert_eq!(patch.perf, perfs[1].perf);
    assert_eq!(patch.voices[2], voices[1]);
    assert_eq!(patch.fseq_name(), "SPEAKS");
    assert_eq!(load(&mut patch, &data, 0, 0), COMPLETE);
    assert_eq!(patch.voices[2], voices[0]);
    assert_eq!(patch.fseq_raw, None);

    // By itself it lacks its voice, and says so.
    let alone = bulk_dump(0x11, 0, 0, &perfs[0].perf);
    assert_eq!(load(&mut patch, &alone, 0, 0), INCOMPLETE);
}

#[test]
fn a_performance_with_eprom_voices_needs_the_eprom() {
    let mut perf = Fs1rState::init_template(0);
    perf.set_part(0, 0x01, 2); // bank PrA
    perf.set_part(0, 0x02, 5);
    for part in 1..4 {
        perf.set_part(part, 0x01, 0);
    }
    let data = bulk_dump(0x11, 0, 0, &perf.perf);
    let file = PatchFile::read(&data);
    let mut bench = Workbench::new();
    let mut patch = Fs1rState::init_template(1);
    assert_eq!(
        bench.file_entry(&mut patch, &file, file.entries[0], 0),
        INCOMPLETE
    );
    let rom = RomFile::new("bank");
    assert!(bench.load_rom(&rom.0));
    assert_eq!(
        bench.file_entry(&mut patch, &file, file.entries[0], 0),
        COMPLETE
    );
    assert_eq!(patch.voice_name(0), "Voice 5");
}

#[test]
fn a_file_without_patches_changes_nothing() {
    let mut rig = Rig::new();
    let before = rig.ed.patch.clone();
    rig.ed.import_syx("notes.txt", b"not a patch at all");
    rig.settle();
    assert_eq!(rig.ed.patch, before);
    assert!(rig.ed.undo_stack.is_empty());
    assert_eq!(
        rig.ed.status_msg.as_deref(),
        Some("NO FS1R OR DX7 PATCH IN notes.txt")
    );
    assert!(rig.ed.file.is_none());
}

#[test]
fn an_imported_fseq_still_plays_after_a_reload() {
    let mut rig = Rig::new();
    let mut raw = fseq("TALKING ");
    raw[32 + 2 + 3] = 0x40; // frame 0, voiced track 4: frequency hi
    raw[32 + 10 + 3] = 0x05; // and lo
    rig.ed.import_syx("f.syx", &bulk_dump(0x60, 0, 0, &raw));
    rig.settle();
    rig.assert_in_sync();

    let mut reloaded = FsvrDevice::new();
    reloaded.set_state(&rig.params.load_patch().unwrap());
    assert_eq!(reloaded.fseq_part(), 0);
    assert_eq!(reloaded.fseq_name(), "TALKING");
    assert_eq!(rig.ed.patch.perf_c_wide(0x1E), 100, "the Fseq's loop end");

    let frames = rig.ed.patch.fseq_frames();
    assert_eq!(frames.len(), 128);
    assert_eq!(
        Fs1rState::fseq_voiced_freq(&frames[0], 3),
        (0x40 << 7) | 0x05
    );
    assert_eq!(Fs1rState::fseq_voiced_freq(&frames[0], 2), 0);

    // A patch without an Fseq doesn't pick up the last one.
    rig.ed.load_template(1);
    rig.ed.set_fx_type(0x58, 5);
    rig.settle();
    assert_eq!(rig.ed.patch.fseq_raw, None);
}

#[test]
fn an_effect_type_brings_its_defaults_into_the_patch() {
    let mut rig = Rig::new();
    for (idx, value) in [(0x58, 13), (0x5B, 20), (0x5F, 9)] {
        let before = rig.ed.patch.clone();
        rig.ed.set_fx_type(idx, value);
        rig.settle();
        let changed = (0..112)
            .filter(|&i| before.perf_fx(i) != rig.ed.patch.perf_fx(i))
            .count();
        assert!(changed > 1, "type at {idx:#x} set only itself");
        rig.assert_in_sync();
    }
}

#[test]
fn revert_goes_back_to_the_loaded_patch() {
    let mut rig = Rig::new();
    rig.ed.load_template(3);
    let loaded = rig.ed.patch.clone();

    rig.ed.push_undo();
    rig.ed.patch.set_voice(0, 0x57, 20);
    rig.ed.persist_and_push_full();
    rig.settle();
    assert_eq!(rig.ed.reference, loaded);
    assert_ne!(rig.ed.patch, loaded);
    rig.assert_in_sync();

    rig.ed.undo();
    rig.settle();
    assert_eq!(rig.ed.patch, loaded);
    rig.assert_in_sync();
}

#[test]
fn renaming_keeps_the_text_as_typed_and_the_notes_on() {
    let mut rig = Rig::new();
    rig.engine.send_midi_direct(&[0x90, 60, 100]);
    rig.settle();
    rig.ed.rename_buf = "My ".into();
    rig.ed.rename();
    rig.settle();
    assert_eq!(rig.ed.rename_buf, "My ");
    assert_eq!(rig.ed.patch.perf_name(), "My");
    assert_ne!(rig.ed.reference.perf_name(), "My");
    rig.engine.process_block(&mut [0.0; 1024], &mut [0.0; 1024]);
    let voices = &rig.ed.shared.active_voices;
    assert_eq!(voices.load(std::sync::atomic::Ordering::Relaxed), 1);
    rig.assert_in_sync();
}

#[test]
fn eprom_patches_load_in_the_editor_the_project_and_the_engine() {
    let file = RomFile::new("load");
    let mut rig = Rig::new();
    let mut bench = Workbench::new();
    assert!(bench.load_rom(&file.0));

    let mut patch = Fs1rState::init_template(0);
    assert!(bench.rom_performance(&mut patch, 5));
    assert_eq!(patch.perf_name(), "Perf 5");
    assert_eq!(patch.voice_name(0), "Voice 5");
    assert!(bench.rom_voice(&mut patch, 2, 9));
    assert_eq!(patch.voice_name(2), "Voice 9");
    assert_eq!(patch.perf_name(), "Perf 5");

    assert!(bench.rom_fseq(&mut patch, 42));
    assert_eq!(patch.fseq_name(), "Fseq  41");
    assert_eq!(patch.perf_c(0x17), 41);
    // With and without the EPROM, the saved patch plays that Fseq on part 1.
    for with_rom in [false, true] {
        let mut dev = FsvrDevice::new();
        if with_rom {
            assert!(dev.load_rom(&file.0));
        }
        dev.set_state(&patch);
        assert_eq!(dev.fseq_part(), 0);
        assert_eq!(dev.fseq_name(), "Fseq  41");
        assert_eq!(dev.get_state(), patch);
    }
    assert!(!bench.rom_fseq(&mut patch, 0));

    // A program change replaces the patch in the engine: the project has it with no editor open.
    let settings = eight_plugin::os_files::UserSettings {
        eprom_path: Some(file.0.clone()),
        ..Default::default()
    };
    rig.engine.setup(&settings);
    rig.engine.send_midi_direct(&[0xB0, 0, 63]); // bank select: preset performances A
    rig.engine.send_midi_direct(&[0xB0, 32, 0x41]);
    rig.engine.send_midi_direct(&[0xC0, 7]);
    rig.engine.process_block(&mut [0.0; 64], &mut [0.0; 64]);
    assert_eq!(rig.params.load_patch().unwrap(), rig.engine.state());
    assert_ne!(
        rig.engine.state().perf_name(),
        Fs1rState::init_template_name(0)
    );
    rig.settle();
    rig.assert_in_sync();
}

#[test]
fn a_program_change_does_not_save_the_knobs_into_the_patch() {
    let file = RomFile::new("knobs");
    let settings = eight_plugin::os_files::UserSettings {
        eprom_path: Some(file.0.clone()),
        ..Default::default()
    };
    let [saved, plain] = [Some(110), None].map(|knob| {
        let mut rig = Rig::new();
        rig.engine.setup(&settings);
        let mut patch = Fs1rState::init_template(0);
        patch.set_part(0, 0x01, 2); // a voice bank, so that a program change picks a voice
        patch.sys[0x08] = 1; // multi mode, where each part takes program changes
        rig.ed.shared.push_state(&patch);
        rig.settle();
        if let Some(v) = knob {
            for cc in 16..20 {
                rig.engine.send_midi_direct(&[0xB0, cc, v]);
            }
        }
        rig.engine.send_midi_direct(&[0xC0, 3]);
        rig.settle();
        rig.params.load_patch().unwrap()
    });
    assert_eq!(saved.voice_name(0), "Voice 3");
    assert_eq!(saved, plain);
}

#[test]
fn only_an_fs1r_eprom_is_taken() {
    let rom = test_rom();
    assert!(EpromCatalog::is_fs1r_image(&rom));
    let swapped: Vec<u8> = rom
        .as_chunks::<2>()
        .0
        .iter()
        .flat_map(|&[a, b]| [b, a])
        .collect();
    assert!(EpromCatalog::is_fs1r_image(&swapped));
    assert!(!EpromCatalog::is_fs1r_image(&rom[1..]));
    for fill in [0x00, 0x20, 0xFF] {
        assert!(!EpromCatalog::is_fs1r_image(&vec![
            fill;
            EpromCatalog::EPROM_LEN
        ]));
    }
}

#[test]
fn knobs_1_to_4_move_every_init_patch() {
    for idx in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let patch = Fs1rState::init_template(idx);
        // Knob 2 is the release, which this held note never gets to.
        for cc in [16, 18, 19] {
            let moved = effect_of_cc(&patch, cc, 110);
            assert!(moved > 1e-4, "CC {cc} on template {idx}: {moved}");
        }
    }
}

#[test]
fn controller_destinations_do_what_their_labels_say() {
    let dest = |name: &str| CTRL_DESTS.iter().position(|d| *d == name).unwrap() as u8;
    let part_byte_after = |dest: u8, at: usize| {
        let mut patch = Fs1rState::init_template(1);
        for set in 1..8 {
            patch.set_perf_c(0x40 + set, 0);
        }
        patch.set_perf_c(0x40, dest);
        let mut dev = FsvrDevice::new();
        dev.set_state(&patch);
        dev.send_cc(0, 16, 10);
        (patch.part(0, at), dev.get_state().part(0, at))
    };
    for (name, at) in [
        ("VOLUME", 0x0B),
        ("PAN", 0x0E),
        ("REV SEND", 0x13),
        ("VAR SEND", 0x12),
        ("FLT CUTOFF", 0x18),
        ("V/N BAL", 0x0A),
    ] {
        let (before, after) = part_byte_after(dest(name), at);
        assert_ne!(before, after, "{name}");
    }
}

#[test]
fn every_page_draws_for_every_init_patch_and_with_an_fseq() {
    let mut rig = Rig::new();
    let ctx = nih_plug_egui::egui::Context::default();
    eight_plugin::params::fs1r_skin().install(&ctx);
    for idx in 0..=Fs1rState::INIT_TEMPLATE_COUNT {
        rig.ed.load_template(idx);
        if idx == Fs1rState::INIT_TEMPLATE_COUNT {
            rig.ed
                .import_syx("f.syx", &bulk_dump(0x60, 0, 0, &fseq("TALKING ")));
        }
        rig.settle();
        let before = rig.ed.patch.clone();
        for page in 0..9 {
            rig.ed.page = page;
            let input = nih_plug_egui::egui::RawInput::default();
            let mut out = ctx.run_ui(input, |ui| rig.ed.show(ui, None));
            out.textures_delta.clear();
            assert_ne!(out.shapes.len(), 0, "page {page}");
        }
        assert_eq!(rig.ed.patch, before, "drawing changed the patch");
    }
}

/// A dropped file, as the window hands it over.
#[derive(Debug)]
struct Dropped(std::path::PathBuf);

impl nih_plug_egui::egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

#[test]
fn a_file_dropped_on_the_window_is_imported_by_its_extension() {
    let dir = std::env::temp_dir().join(format!("eight-rs-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rig = Rig::new();
    let ctx = nih_plug_egui::egui::Context::default();
    eight_plugin::params::fs1r_skin().install(&ctx);
    let mut drop = |name: &str, bytes: &[u8]| {
        let path = dir.join(name);
        std::fs::write(&path, bytes).unwrap();
        let input = nih_plug_egui::egui::RawInput {
            dropped_files: vec![Arc::new(Dropped(path))],
            ..Default::default()
        };
        ctx.run_ui(input, |ui| rig.ed.show(ui, None))
            .drop_without_applying_deltas();
        rig.ed.status_msg.clone().unwrap_or_default()
    };
    let syx = drop("F.SYX", &bulk_dump(0x60, 0, 0, &fseq("TALKING ")));
    assert!(syx.contains("TALKING"), "{syx}");
    let short = drop("short.bin", &[0; 16]);
    assert!(short.contains("EPROM"), "{short}");
    assert!(drop("notes.txt", b"").contains("DROP A .SYX"));
    std::fs::remove_dir_all(&dir).unwrap();
}
