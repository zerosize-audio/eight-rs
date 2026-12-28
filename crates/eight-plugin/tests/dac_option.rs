// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! SETUP → DAC EMULATION: off at first, kept in the settings, and heard only when it is on.

use std::sync::Arc;

use eight_core::FsvrDevice;
use eight_core::dac::Dac;
use eight_plugin::engine::{Engine, EngineCmd, Shared};
use eight_plugin::os_files::UserSettings;

const BLOCK: usize = 480;

fn engine(dac: bool, rate: f64) -> (Arc<Shared>, Engine) {
    let shared = Arc::new(Shared::new());
    let mut engine = Engine::new(Arc::clone(&shared));
    engine.setup(&UserSettings {
        dac,
        ..UserSettings::default()
    });
    engine.set_sample_rate(rate);
    (shared, engine)
}

fn play(engine: &mut Engine, blocks: usize) -> [Vec<f32>; 2] {
    let mut out = [vec![0.0; blocks * BLOCK], vec![0.0; blocks * BLOCK]];
    let [l, r] = &mut out;
    for (l, r) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
        engine.process_block(l, r);
    }
    out
}

#[test]
fn it_is_off_at_first_and_in_settings_from_before_it_existed() {
    assert!(!UserSettings::default().dac);
    let old: UserSettings = serde_json::from_str(r#"{"polyphony": 96, "bend14": false}"#).unwrap();
    assert!(!old.dac && old.polyphony == 96 && !old.bend14);
    let on = UserSettings { dac: true, ..old };
    let read: UserSettings = serde_json::from_str(&serde_json::to_string(&on).unwrap()).unwrap();
    assert!(read.dac);
}

#[test]
fn it_filters_the_engine_and_nothing_else() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        let [plain, converted] = [false, true].map(|on| {
            let (_shared, mut engine) = engine(on, rate);
            engine.send_midi_direct(&[0x90, 60, 100]);
            play(&mut engine, 50)
        });
        assert!(plain[0].iter().any(|x| x.abs() > 0.01), "{rate}: silent");
        assert_ne!(plain, converted, "{rate}");
        let mut dac = Dac::new(rate);
        dac.start(true);
        let [mut l, mut r] = plain;
        dac.process(&mut l, &mut r);
        assert_eq!([l, r], converted, "{rate}");
    }
}

#[test]
fn it_can_be_switched_while_playing_and_outlasts_a_new_device() {
    let (_shared, mut plain) = engine(false, 48_000.0);
    let (shared, mut switched) = engine(false, 48_000.0);
    for engine in [&mut plain, &mut switched] {
        engine.send_midi_direct(&[0x90, 60, 100]);
    }
    assert_eq!(play(&mut plain, 20), play(&mut switched, 20));
    shared.push_cmd(EngineCmd::SetDac(true));
    assert_ne!(play(&mut plain, 20), play(&mut switched, 20));
    shared.push_cmd(EngineCmd::SetDac(false));
    play(&mut plain, 3);
    play(&mut switched, 3);
    assert_eq!(play(&mut plain, 20), play(&mut switched, 20));

    let (shared, mut switched) = engine(true, 48_000.0);
    let (other, mut plain) = engine(false, 48_000.0);
    for (shared, engine) in [(&shared, &mut switched), (&other, &mut plain)] {
        shared.push_cmd(EngineCmd::SwapDevice(FsvrDevice::new()));
        engine.drain_commands();
        shared.push_state(&eight_core::Fs1rState::init_template(0));
        engine.drain_commands();
        engine.send_midi_direct(&[0x90, 60, 100]);
    }
    assert_ne!(play(&mut plain, 20), play(&mut switched, 20));
}
