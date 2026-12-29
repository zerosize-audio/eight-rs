// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The parameter table against the engine: every parameter FSVR's core has can be edited, and an
//! edit reaches the engine as it is in the editor's own state.

use std::collections::HashSet;

use eight_core::fs1r_params::{Block, PARAMS, Param, Target};
use eight_core::{Fs1rState, FsvrDevice};
use serde_json::Value;

/// The places a parameter exists in.
fn targets(param: &Param) -> Vec<Target> {
    let (parts, ops) = match param.block {
        Block::System | Block::Performance => (1, 1),
        Block::Part | Block::Voice => (4, 1),
        Block::Operator => (4, 8),
    };
    (0..parts)
        .flat_map(|part| (0..ops).map(move |op| Target { part, op }))
        .collect()
}

#[test]
fn the_table_has_every_parameter_of_the_core() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../vendor/FSVR/plugin/generated/parameterDescriptions_fs1r.json"
    );
    let core: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let ours: HashSet<_> = PARAMS.iter().map(|p| (p.block as u8, p.offset)).collect();
    let core = core["parameters"].as_array().unwrap();
    assert!(core.len() >= 893);
    for param in core {
        let [high, mid, low] = [0, 1, 2].map(|i| param["address"][i].as_u64().unwrap() as u16);
        let offset = mid * 128 + low;
        let place = match high {
            0x00 => (Block::System, offset),
            0x10 => (Block::Performance, offset),
            0x30..0x34 => (Block::Part, low),
            0x40..0x44 => (Block::Voice, offset),
            0x60..0x64 => (Block::Operator, low),
            _ => panic!("unknown block of {param}"),
        };
        assert!(ours.contains(&(place.0 as u8, place.1)), "no {param}");
    }
}

#[test]
fn values_keep_to_their_bits_and_have_a_text() {
    let blank = Fs1rState::blank();
    for param in &PARAMS {
        let Some(view) = param.view(&blank) else {
            continue;
        };
        for at in targets(param) {
            for index in [0, view.count() / 2, view.count() - 1] {
                let mut state = blank.clone();
                let value = view.value(index);
                state.set_param(param, at, value);
                assert_eq!(state.param(param, at), value, "{}", param.id);
                assert_eq!(view.index(value), index, "{}", param.id);
                assert!(!view.text(index).is_empty(), "{}", param.id);
                // Nothing else moved
                state.set_param(param, at, blank.param(param, at));
                assert_eq!(state, blank, "{}", param.id);
            }
        }
    }
}

#[test]
fn every_edit_reaches_the_engine() {
    let mut dev = FsvrDevice::new();
    let mut state = Fs1rState::init_template(0);
    dev.set_state(&state);
    // An effect type brings its own parameter values with it, so the types stay as they are.
    let edited = PARAMS.iter().filter(|p| {
        !matches!(p.id.rsplit_once('.'), Some((_, "type"))) || p.block != Block::Performance
    });
    for param in edited {
        let Some(view) = param.view(&state) else {
            continue;
        };
        for at in targets(param) {
            let now = view.index(state.param(param, at));
            let next = if now + 1 < view.count() {
                now + 1
            } else {
                now - 1
            };
            let message = state.set_param(param, at, view.value(next));
            dev.send_midi(&message);
        }
    }
    let mut audio = [vec![0.0_f32; 4800], vec![0.0_f32; 4800]];
    let [left, right] = &mut audio;
    dev.process(left, right);
    let engine = dev.get_state();
    let lost: Vec<_> = PARAMS
        .iter()
        .flat_map(|p| targets(p).into_iter().map(move |at| (p, at)))
        .filter(|&(p, at)| engine.param(p, at) != state.param(p, at))
        .map(|(p, at)| (p.id, at, state.param(p, at), engine.param(p, at)))
        .collect();
    assert!(lost.is_empty(), "sent, but not in the engine: {lost:#?}");
}
