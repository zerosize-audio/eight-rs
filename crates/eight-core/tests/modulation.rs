// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The engine's inputs and outputs for XMOD.

use eight_core::fs1r_params::{Param, Target};
use eight_core::modulation::{Input, Output};
use eight_core::{FEED_FRAMES, Fs1rState, FsvrDevice, Modulation};

const BLOCK: usize = 500;
type Stereo = [Vec<f32>; 2];

/// A patch with everything on: four voiced operators, noise, a filter and a second part.
fn patch() -> Fs1rState {
    let mut state = Fs1rState::init_template(0);
    let mut set = |id: &str, op: usize, value: u16| {
        let param = Param::by_id(id).unwrap_or_else(|| panic!("no {id}"));
        for part in 0..4 {
            state.set_param(param, Target { part, op }, value);
        }
    };
    set("part.filter_sw", 0, 1);
    set("voice.filter.cutoff", 0, 70);
    set("voice.filter.resonance", 0, 40);
    for op in 0..4 {
        set("op.v.level", op, 90);
        set("op.v.eg_l1", op, 99);
        set("op.v.eg_l2", op, 99);
        set("op.v.eg_l3", op, 99);
    }
    set("op.u.coarse", 0, 10);
    set("op.u.bandwidth", 0, 60);
    set("op.u.level", 0, 90);
    set("op.u.eg_l1", 0, 99);
    set("op.u.eg_l2", 0, 99);
    set("op.u.eg_l3", 0, 99);
    state
}

fn device(state: &Fs1rState) -> FsvrDevice {
    let mut dev = FsvrDevice::new();
    assert!(dev.set_state(state));
    dev.send_note_on(0, 60, 100);
    dev.send_note_on(0, 67, 100);
    dev
}

fn render<'a>(
    dev: &mut FsvrDevice,
    blocks: usize,
    mut plug: impl FnMut(&mut Modulation<'a>, usize),
) -> Stereo {
    let mut out = [vec![0.0; blocks * BLOCK], vec![0.0; blocks * BLOCK]];
    let [l, r] = &mut out;
    let sides = l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK));
    for (i, (l, r)) in sides.enumerate() {
        let mut modulation = Modulation::new(BLOCK);
        plug(&mut modulation, i);
        dev.render([l, r], &mut modulation);
    }
    out
}

fn peak(signal: &[f32]) -> f32 {
    signal.iter().fold(0.0, |peak, x| peak.max(x.abs()))
}

#[test]
fn nothing_connected_is_the_same_to_the_bit() {
    let state = patch();
    let plain = {
        let mut dev = device(&state);
        let mut out = [vec![0.0; 60 * BLOCK], vec![0.0; 60 * BLOCK]];
        let [l, r] = &mut out;
        for (l, r) in l.chunks_mut(BLOCK).zip(r.chunks_mut(BLOCK)) {
            dev.process(l, r);
        }
        out
    };
    assert!(peak(&plain[0]) > 0.01, "the patch is silent");
    assert_eq!(render(&mut device(&state), 60, |_, _| {}), plain);

    // Listening changes nothing either.
    let mut heard = vec![vec![0.0; BLOCK]; 39];
    let outputs: Vec<Output> = (0..8)
        .flat_map(|op| {
            [
                Output::Voiced(op),
                Output::Unvoiced(op),
                Output::VoicedEg(op),
                Output::UnvoicedEg(op),
            ]
        })
        .chain([Output::Lfo1, Output::Lfo2, Output::PitchEg])
        .chain([Output::FilterEg, Output::Fseq])
        .chain([Output::Part(0), Output::Part(1)])
        .collect();
    assert_eq!(outputs.len(), heard.len());
    let mut dev = device(&state);
    let mut out = [Vec::new(), Vec::new()];
    for _ in 0..60 {
        let (mut l, mut r) = (vec![0.0; BLOCK], vec![0.0; BLOCK]);
        let mut modulation = Modulation::new(BLOCK);
        for (output, buffer) in outputs.iter().zip(&mut heard) {
            buffer.fill(0.0);
            modulation.listen(*output, buffer);
        }
        dev.render([&mut l, &mut r], &mut modulation);
        out[0].append(&mut l);
        out[1].append(&mut r);
    }
    assert_eq!(out, plain);
    assert!(peak(&heard[0]) > 0.01, "no voiced operator");
    assert!(peak(&heard[1]) > 0.001, "no unvoiced operator");
    assert!(peak(&heard[2]) > 0.1, "no envelope");
    assert!(peak(&heard[37]) > 0.01, "no part");
}

#[test]
fn both_halves_make_what_process_makes() {
    let state = patch();
    for rate in [44_100.0, 48_000.0, 96_000.0, 192_000.0] {
        let mut whole = device(&state);
        let mut halves = device(&state);
        whole.set_sample_rate(rate);
        halves.set_sample_rate(rate);
        for n in [1, 64, 500, 37, 1024, 2, 300] {
            let mut a = [vec![0.0; n], vec![0.0; n]];
            let mut b = [vec![0.0; n], vec![0.0; n]];
            let [l, r] = &mut a;
            whole.process(l, r);
            let [l, r] = &mut b;
            if halves.is_native_rate() {
                halves.render([l, r], &mut Modulation::new(n));
            } else {
                let mut done = 0;
                loop {
                    done += halves.read(&mut l[done..], &mut r[done..]);
                    if done == n {
                        break;
                    }
                    let (mut l, mut r) = ([0.0; FEED_FRAMES], [0.0; FEED_FRAMES]);
                    halves.render([&mut l, &mut r], &mut Modulation::new(FEED_FRAMES));
                    halves.feed(&l, &r);
                }
            }
            assert!(a == b, "{n} samples at {rate} Hz");
        }
    }
}

#[test]
fn a_moved_parameter_leaves_the_patch_alone() {
    let state = patch();
    let before = device(&state).get_state_bytes();
    let plain = render(&mut device(&state), 40, |_, _| {});
    let up = vec![0.2; BLOCK];
    for id in ["voice.filter.cutoff", "part.pan", "op.v.level", "fx.rev"] {
        let param = Param::by_id(id).unwrap();
        let view = param.view(&state).unwrap();
        let mut dev = device(&state);
        let moved = render(&mut dev, 40, |m, i| {
            if i < 20 {
                assert!(m.shift(param, &view, None, 0, &up));
            }
        });
        if id != "fx.rev" {
            assert!(moved != plain, "{id} does nothing");
        }
        assert!(dev.get_state_bytes() == before, "{id} stays in the patch");
    }
    // A note that starts while a parameter is moved leaves it alone too, and so does an edit.
    let param = Param::by_id("op.v.eg_t1").unwrap();
    let view = param.view(&state).unwrap();
    let mut dev = device(&state);
    render(&mut dev, 2, |m, _| {
        assert!(m.shift(param, &view, None, 0, &up));
    });
    dev.send_note_on(0, 72, 90);
    assert!(dev.get_state_bytes() == before);
    let mut edited = state.clone();
    let volume = Param::by_id("part.volume").unwrap();
    let edit = edited.set_param(volume, Target::default(), 11);
    dev.send_midi(&edit);
    render(&mut dev, 2, |m, _| {
        assert!(m.shift(param, &view, None, 0, &up));
    });
    let mut other = device(&state);
    other.send_midi(&edit);
    assert!(dev.get_state_bytes() == other.get_state_bytes());
}

#[test]
fn a_synth_that_was_modulated_goes_back_to_its_own_sound() {
    // Held notes on a patch without effects: the levels settle, so the sound must come back.
    let mut state = patch();
    for id in ["part.var_send", "part.rev_send"] {
        state.set_param(Param::by_id(id).unwrap(), Target::default(), 0);
    }
    let up = vec![0.15; BLOCK];
    let param = Param::by_id("op.v.level").unwrap();
    let view = param.view(&state).unwrap();
    let mut moved = device(&state);
    render(&mut moved, 20, |m, _| {
        m.shift(param, &view, None, 0, &up);
    });
    let after = render(&mut moved, 100, |_, _| {});
    let mut plain = device(&state);
    render(&mut plain, 20, |_, _| {});
    let never = render(&mut plain, 100, |_, _| {});
    let tail = 60 * BLOCK..;
    let far = after[0][tail.clone()]
        .iter()
        .zip(&never[0][tail])
        .fold(0.0_f32, |far, (a, b)| far.max((a - b).abs()));
    assert!(far < 1e-3 * peak(&never[0]), "{far}");
}

/// The level of one frequency.
fn tone(signal: &[f32], hz: f64) -> f64 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, x) in signal.iter().enumerate() {
        let window = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / signal.len() as f64).cos();
        let phase = std::f64::consts::TAU * hz * i as f64 / 48_000.0;
        re += window * f64::from(*x) * phase.cos();
        im += window * f64::from(*x) * phase.sin();
    }
    4.0 * re.hypot(im) / signal.len() as f64
}

/// One held sine at the pitch of the key, from the template's carrier, without effects.
fn sine() -> Fs1rState {
    let mut state = Fs1rState::init_template(0);
    let mut set = |id: &str, op: usize, value: u16| {
        let param = Param::by_id(id).unwrap_or_else(|| panic!("no {id}"));
        state.set_param(param, Target { part: 0, op }, value);
    };
    for op in (0..8).filter(|op| *op != 3) {
        set("op.v.level", op, 0);
    }
    set("op.v.eg_l2", 3, 99);
    set("op.v.eg_l3", 3, 99);
    set("part.var_send", 0, 0);
    set("part.rev_send", 0, 0);
    state
}

#[test]
fn an_input_moves_the_sound_by_its_unit() {
    let hz = 440.0 * 2.0_f64.powf(-9.0 / 12.0);
    let state = sine();
    let start = |state: &Fs1rState| {
        let mut dev = FsvrDevice::new();
        dev.set_state(state);
        dev.send_note_on(0, 60, 100);
        render(&mut dev, 20, |_, _| {});
        dev
    };
    let plain = render(&mut start(&state), 40, |_, _| {});
    let level = tone(&plain[0], hz);
    assert!(level > 0.01, "{level}");

    // 12 semitones are an octave.
    let octave = vec![12.0; BLOCK];
    let up = render(&mut start(&state), 40, |m, _| {
        m.send(Input::Pitch, 0, &octave);
    });
    assert!((tone(&up[0], 2.0 * hz) / level - 1.0).abs() < 0.05);
    assert!(tone(&up[0], hz) < 0.01 * level);

    // The gain is 1 plus the input.
    let half = vec![-0.5; BLOCK];
    let quiet = render(&mut start(&state), 40, |m, _| {
        m.send(Input::Level, 0, &half);
    });
    assert!((tone(&quiet[0], hz) / level - 0.5).abs() < 0.01);

    // Phase modulation at audio rate: J1 to both sides of the tone. A block holds five whole
    // turns of 480 Hz.
    let depth = 0.1;
    let sway: Vec<f32> = (0..BLOCK)
        .map(|i| (depth * (std::f64::consts::TAU * 480.0 * i as f64 / 48_000.0).sin()) as f32)
        .collect();
    let bent = render(&mut start(&state), 40, |m, _| {
        m.send(Input::Phase, 0, &sway);
    });
    let index = std::f64::consts::TAU * depth;
    let j1 = index / 2.0 - index.powi(3) / 16.0;
    for side in [hz + 480.0, 480.0 - hz] {
        let found = tone(&bent[0], side) / level;
        assert!((found - j1).abs() < 0.02, "{side} Hz: {found}, not {j1}");
    }
}

#[test]
fn an_octave_of_cutoff_is_an_octave() {
    // Noise through the 24 dB lowpass, settled: twice as high, it lets as much through at 2 f as
    // it did at f. The filter's own cutoff parameter has the step of a semitone.
    let mut state = patch();
    let mut set = |id: &str, value: u16| {
        let param = Param::by_id(id).unwrap();
        state.set_param(param, Target::default(), value);
    };
    set("voice.filter.cutoff", 60);
    set("voice.filter.key_depth", 64);
    let param = Param::by_id("voice.filter.cutoff").unwrap();
    let view = param.view(&state).unwrap();
    let (octave, steps) = (vec![1.0; BLOCK], vec![12.0 / 127.0; BLOCK]);
    let input = render(&mut device(&state), 100, |m, _| {
        m.send(Input::Cutoff, 0, &octave);
    });
    let stored = render(&mut device(&state), 100, |m, _| {
        m.shift(param, &view, Some(0), 0, &steps);
    });
    let plain = render(&mut device(&state), 100, |_, _| {});
    let tail = 60 * BLOCK..;
    let far = |a: &Stereo, b: &Stereo| -> f32 {
        let pairs = a[0][tail.clone()].iter().zip(&b[0][tail.clone()]);
        pairs.map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt()
    };
    let moved = far(&input, &plain);
    let error = far(&input, &stored);
    assert!(error < 0.02 * moved, "{error} of {moved}");
}
