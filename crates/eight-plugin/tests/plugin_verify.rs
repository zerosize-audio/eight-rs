// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

use std::sync::Arc;

use eight_core::Fs1rState;
use eight_plugin::engine::{Engine, EngineCmd, Shared};
use eight_plugin::params::EightParams;

#[test]
fn plugin_engine_renders_audio_and_persists_patch_state() {
    let params = Arc::new(EightParams::default());
    let shared = Arc::new(Shared::new());
    let mut engine = Engine::new(Arc::clone(&shared));
    engine.set_sample_rate(48_000.0);

    // Edit patch, persist into DAW params, reload from DAW params
    let mut s = Fs1rState::init_template(2); // Glass Bell
    s.set_perf_name("My Bell");
    s.set_voice(0, 0x57, 72);
    params.store_patch(&s);
    let restored = params.load_patch().expect("DAW patch restore failed");
    assert_eq!(restored.perf_name(), "My Bell");
    assert_eq!(restored.voice(0, 0x57), 72);

    shared.push_cmd(EngineCmd::SetState(Box::new(restored)));
    engine.drain_commands();
    engine.send_midi_direct(&[0x90, 60, 110]);

    let mut l = vec![0.0f32; 512];
    let mut r = vec![0.0f32; 512];
    let mut energy = 0.0f64;
    for _ in 0..16 {
        engine.process_block(&mut l, &mut r);
        energy += l.iter().map(|&x| f64::from(x * x)).sum::<f64>();
    }
    assert!(energy > 0.1, "plugin engine produced silent output");

    // Verify analyzer ring received live samples
    let mut snap_l = vec![0.0f32; 4096];
    let mut snap_r = vec![0.0f32; 4096];
    shared.analyzer.snapshot_latest(&mut snap_l, &mut snap_r);
    let ring_energy: f64 = snap_l.iter().map(|&x| f64::from(x * x)).sum();
    assert!(ring_energy > 0.01, "analyzer ring did not receive audio");
}

#[test]
fn engine_cmd_stays_compact_and_hex_rejects_bad_input() {
    use eight_plugin::params::{hex_decode, hex_encode};

    assert!(
        std::mem::size_of::<EngineCmd>() <= 64,
        "EngineCmd regressed in size: {} bytes",
        std::mem::size_of::<EngineCmd>()
    );
    let sample = [0xF0u8, 0x43, 0x00, 0x5E, 0xF7];
    let encoded = hex_encode(&sample);
    assert_eq!(hex_decode(&encoded).as_deref(), Some(sample.as_slice()));
    assert_eq!(hex_decode("F04"), None);
    assert_eq!(hex_decode("ZZ"), None);
}
