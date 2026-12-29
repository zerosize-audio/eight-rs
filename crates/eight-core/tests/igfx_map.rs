// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The randomizer's parameter list: what the training was given is what the plugin has, and a
//! preset comes back from the engine as it went in.

use eight_core::igfx_map::{
    IGFX_PARAM_COUNT, IGFX_SCHEMA_HASH, SLOTS, SlotKind, apply_igfx_params_scoped,
    extract_igfx_params, manifest_json,
};
use eight_core::{Fs1rState, FsvrDevice};

#[test]
fn the_list_is_the_one_the_model_was_trained_on() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../igfx/param_manifest.json"
    );
    let stored = std::fs::read_to_string(path).unwrap();
    assert_eq!(stored.replace("\r\n", "\n"), manifest_json());

    assert_eq!(SLOTS.len(), IGFX_PARAM_COUNT);
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for slot in SLOTS.iter() {
        let (kind, max, width) = match slot.kind {
            SlotKind::Switch => ("switch", 1, 1),
            SlotKind::Choice if slot.count <= 16 => ("enum", slot.count - 1, slot.count),
            SlotKind::Choice | SlotKind::Steps => ("integer", slot.count - 1, 1),
            SlotKind::Fraction => ("continuous", 1, 1),
        };
        let line = format!("{}:{kind}:0.000000:{max}.000000:{width}\n", slot.id());
        for byte in line.bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3);
        }
    }
    assert_eq!(hash, IGFX_SCHEMA_HASH, "the hash is 0x{hash:016X}");
}

#[test]
fn presets_come_back_from_the_engine() {
    let mut dev = FsvrDevice::new();
    let mut seed = 1_u64;
    let mut random = || {
        seed = seed.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
        (seed >> 40) as f32 / (1_u64 << 24) as f32
    };
    for _ in 0..200 {
        let values: Vec<f32> = SLOTS
            .iter()
            .map(|slot| match slot.count {
                0 => random(),
                count => (random() * count as f32).floor(),
            })
            .collect();
        let mut state = Fs1rState::init_template(3);
        apply_igfx_params_scoped(&mut state, 0, &values, 0);
        let read = extract_igfx_params(&state, 0);
        for ((slot, value), read) in SLOTS.iter().zip(&values).zip(&read) {
            // A rescued carrier may be louder than asked
            if slot.kind != SlotKind::Fraction && !slot.id().ends_with(".v.level") {
                assert_eq!(value, read, "{}", slot.id());
            }
        }

        assert!(dev.set_state(&state));
        let (mut left, mut right) = ([0.0; 256], [0.0; 256]);
        dev.process(&mut left, &mut right);
        assert_eq!(dev.get_state(), state);
    }
}
