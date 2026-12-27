// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! What the editor shows, what the project saves and what the engine plays have to be one patch.

use std::path::PathBuf;
use std::sync::Arc;

use eight_core::patch::EpromCatalog;
use eight_core::sysex::{CTRL_DESTS, bulk_dump};
use eight_core::{Fs1rState, FsvrDevice};
use eight_plugin::editor::EditorUi;
use eight_plugin::engine::{Engine, Shared};
use eight_plugin::params::EightParams;
use eight_plugin::workbench::{Imported, Workbench};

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

#[test]
fn export_and_import_bring_the_whole_patch_back() {
    for idx in 0..Fs1rState::INIT_TEMPLATE_COUNT {
        let mut patch = Fs1rState::init_template(idx);
        patch.set_voice_name(3, "Fourth");
        patch.fseq_raw = Some(fseq("MINE    "));
        let mut got = Fs1rState::init_template(idx + 1);
        let done = Workbench::new().import(&mut got, &patch.to_sysex_stream(), 0);
        assert_eq!(
            done,
            Some(Imported {
                loaded: 6,
                skipped: 0
            })
        );
        assert_eq!(got, patch, "{}", Fs1rState::init_template_name(idx));
    }
}

#[test]
fn import_takes_the_first_voice_of_a_bank_and_says_so() {
    let voices = [2, 3, 4].map(Fs1rState::init_template);
    let bank: Vec<u8> = (0u8..)
        .zip(&voices)
        .flat_map(|(i, v)| bulk_dump(0x51, 0, i, &v.voices[0]))
        .collect();
    let mut patch = Fs1rState::init_template(0);
    let done = Workbench::new().import(&mut patch, &bank, 1);
    assert_eq!(
        done,
        Some(Imported {
            loaded: 1,
            skipped: 2
        })
    );
    assert_eq!(patch.voices[1], voices[0].voices[0]);
    assert_eq!(patch.voices[0], Fs1rState::init_template(0).voices[0]);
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
            let out = ctx.run(input, |ctx| rig.ed.show(ctx, None));
            assert_ne!(out.shapes.len(), 0, "page {page}");
        }
        assert_eq!(rig.ed.patch, before, "drawing changed the patch");
    }
}
