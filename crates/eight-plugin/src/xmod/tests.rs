// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

use eight_core::Fs1rState;
use eight_core::fs1r_params::{Param, Target};
use nih_plug_egui::egui;
use zerosize_ui::metrics;
use zerosize_xmod::conformance::{Conformance, id_list};
use zerosize_xmod::{Address, RouteState};

use crate::engine::{Engine as Plugin, EngineCmd, Shared};

use super::*;

const BLOCK: usize = 64;

/// Sets a parameter in every part, and in every operator.
fn set(state: &mut Fs1rState, id: &str, value: u16) {
    let param = Param::by_id(id).unwrap_or_else(|| panic!("no {id}"));
    for part in 0..4 {
        for op in 0..8 {
            state.set_param(param, Target { part, op }, value);
        }
    }
}

/// Four parts that sound different, with everything on that one patch can have at once.
fn patch() -> Fs1rState {
    let mut state = Fs1rState::init_template(1);
    let mut all = |settings: &[(&str, u16)]| {
        for (id, value) in settings {
            set(&mut state, id, *value);
        }
    };
    all(&[
        ("part.bank", 1),
        ("part.rcv_ch", 0),
        ("part.rcv_max", 127),
        ("part.poly", 1),
        ("part.filter_sw", 1),
        ("part.cutoff", 50),
        ("part.vel_depth", 80),
        ("part.vel_offset", 60),
        ("part.vn_balance", 60),
        ("part.pan_scaling", 60),
        ("part.pan_lfo", 40),
        ("part.ins_sw", 1),
        ("part.dry", 100),
        ("part.var_send", 90),
        ("part.rev_send", 90),
        ("part.volume", 100),
        ("part.expr_low", 20),
        ("part.formant", 90),
        ("part.fm", 90),
        ("part.note_high", 127),
        ("part.vel_high", 127),
        ("part.vel_low", 1),
        ("part.bend_up", 70),
        ("part.bend_down", 52),
    ]);
    all(&[
        ("voice.alg", 85),
        ("voice.feedback", 4),
        ("voice.lfo1.speed", 90),
        ("voice.lfo1.delay", 5),
        ("voice.lfo1.pitch", 40),
        ("voice.lfo1.amp", 50),
        ("voice.lfo1.freq", 50),
        ("voice.lfo2.speed", 100),
        ("voice.lfo2.phase", 1),
        ("voice.lfo2.key_sync", 1),
        ("voice.peg.l0", 70),
        ("voice.peg.l1", 30),
        ("voice.peg.l2", 60),
        ("voice.peg.l3", 50),
        ("voice.peg.l4", 80),
        ("voice.peg.t1", 25),
        ("voice.peg.t2", 25),
        ("voice.peg.t3", 25),
        ("voice.peg.t4", 25),
        ("voice.peg.vel", 4),
        ("voice.peg.range", 1),
        ("voice.peg.time_scale", 3),
        ("voice.filter.cutoff", 60),
        ("voice.filter.resonance", 60),
        ("voice.filter.eg_depth", 100),
        ("voice.filter.eg_l1", 90),
        ("voice.filter.eg_l2", 40),
        ("voice.filter.eg_l3", 70),
        ("voice.filter.eg_l4", 30),
        ("voice.filter.eg_t1", 20),
        ("voice.filter.eg_t2", 20),
        ("voice.filter.eg_t3", 20),
        ("voice.filter.eg_t4", 20),
        ("voice.filter.eg_time_scale", 3),
        ("voice.filter.lfo1", 40),
        ("voice.filter.lfo2", 40),
        ("voice.filter.key_depth", 100),
        ("voice.filter.key_point", 40),
    ]);
    for layer in ["v", "u"] {
        let op = |id: &str, value| (format!("op.{layer}.{id}"), value);
        let mut settings = vec![
            op("level", 90),
            op("coarse", 5),
            op("fine", 20),
            op("note_scaling", 60),
            op("skirt", 3),
            op("feg_init", 70),
            op("feg_attack_level", 40),
            op("feg_attack", 25),
            op("feg_decay", 25),
            op("eg_l1", 99),
            op("eg_l2", 60),
            op("eg_l3", 90),
            op("eg_l4", 20),
            op("eg_t1", 25),
            op("eg_t2", 25),
            op("eg_t3", 25),
            op("eg_t4", 25),
            op("eg_hold", 10),
            op("eg_time_scale", 3),
            op("bw_bias", 11),
            op("freq_bias", 11),
            op("freq_vel", 11),
            op("freq_mod", 5),
            op("amp_vel", 11),
            op("amp_mod", 5),
            op("eg_bias", 10),
        ];
        settings.extend(match layer {
            "v" => vec![
                op("form", 7),
                op("band_ratio", 50),
                op("detune", 20),
                op("ls_break", 40),
                op("ls_left_depth", 40),
                op("ls_right_depth", 40),
                op("pitch_mod", 5),
            ],
            _ => vec![
                op("bandwidth", 50),
                op("resonance", 3),
                op("level_key_scale", 11),
            ],
        });
        for (id, value) in &settings {
            set(&mut state, id, *value);
        }
    }
    // The operators in question
    for n in 1..=5 {
        for (knob, depth) in [("formant", 100), ("fm", 100)] {
            set(&mut state, &format!("voice.{knob}_ctrl.{n}.op"), n);
            set(
                &mut state,
                &format!("voice.{knob}_ctrl.{n}.dest"),
                1 + n % 3,
            );
            set(&mut state, &format!("voice.{knob}_ctrl.{n}.layer"), n % 2);
            set(&mut state, &format!("voice.{knob}_ctrl.{n}.depth"), depth);
        }
    }
    // The wheel moves the biases, the pitch, the volume, the Fseq's speed and an effect.
    for (n, dest) in [36, 37, 38, 35, 34, 17, 46, 1].into_iter().enumerate() {
        let n = n + 1;
        set(&mut state, &format!("ctrl.{n}.dest"), dest);
        set(&mut state, &format!("ctrl.{n}.src.mw"), 1);
        set(&mut state, &format!("ctrl.{n}.depth"), 80);
        for part in 1..=4 {
            set(&mut state, &format!("ctrl.{n}.part{part}"), 1);
        }
    }
    state
}

/// One voice a part that glides, and fixed operators.
fn mono() -> Fs1rState {
    let mut state = patch();
    for (id, value) in [
        ("part.poly", 0),
        ("part.porta", 1),
        ("part.porta_mode", 1),
        ("part.porta_time", 70),
        ("op.v.form", 6),
        ("op.v.mode", 1),
        ("op.v.key_sync", 1),
        ("op.v.phase", 30),
    ] {
        set(&mut state, id, value);
    }
    state
}

/// A formant sequence plays the first part.
fn sequence() -> Fs1rState {
    let mut state = patch();
    let mut fseq = vec![0; 32 + 128 * 50];
    fseq[..8].copy_from_slice(b"Test    ");
    (fseq[0x15], fseq[0x1F]) = (64, 127);
    for (i, frame) in fseq[32..].as_chunks_mut::<50>().0.iter_mut().enumerate() {
        for (k, byte) in frame.iter_mut().enumerate() {
            *byte = if k < 2 {
                60
            } else {
                40 + (i * 7 + k * 5) as u8 % 48
            };
        }
    }
    state.fseq_raw = Some(fseq);
    for (id, value) in [
        ("fseq.part", 1),
        ("fseq.play_mode", 2),
        ("fseq.speed", 1000),
        ("fseq.start", 5),
        ("fseq.loop_start", 10),
        ("fseq.loop_end", 30),
        ("fseq.speed_vel", 4),
        ("fseq.level_vel", 100),
        ("fseq.trigger", 1),
        ("op.v.fseq_sw", 1),
        ("op.u.fseq_sw", 1),
    ] {
        match id {
            "op.v.fseq_sw" | "op.u.fseq_sw" => {
                for op in 1..=8 {
                    set(&mut state, &id.replace("op.", &format!("op.{op}.")), value);
                }
            }
            _ => set(&mut state, id, value),
        }
    }
    state
}

/// Effects of these types, each with its own values.
fn effects(types: [u16; 3]) -> Fs1rState {
    let mut state = patch();
    let sent = [
        ("fx.rev.return", 100),
        ("fx.var.return", 100),
        ("fx.var.to_rev", 60),
        ("fx.ins.level", 100),
        ("fx.ins.to_rev", 60),
        ("fx.ins.to_var", 60),
        ("fx.eq.low_gain", 76),
        ("fx.eq.mid_gain", 76),
        ("fx.eq.high_gain", 76),
        ("fx.eq.low_shape", 1),
        ("fx.eq.high_freq", 45),
    ];
    for (id, value) in sent {
        set(&mut state, id, value);
    }
    for (id, kind) in ["fx.rev", "fx.var", "fx.ins"].into_iter().zip(types) {
        set(&mut state, &format!("{id}.type"), kind);
        for n in 1..=16 {
            let id = if n == 1 {
                id.to_owned()
            } else {
                format!("{id}.p{n}")
            };
            let param = Param::by_id(&id).unwrap();
            if let Some(view) = param.view(&state) {
                // Times are the long ones, and a test is short.
                let range = view.max - view.min;
                let share = if range > 1000 {
                    range / 60
                } else {
                    range * 2 / 3
                };
                set(&mut state, &id, view.min + share);
            }
        }
    }
    // The room answers while the test still listens.
    set(&mut state, "fx.rev.p3", 5);
    state
}

fn synth_with(state: &Fs1rState) -> Patched {
    let mut device = FsvrDevice::new();
    assert!(device.set_state(state));
    let mut synth = Patched::from(device);
    synth.prepare(BLOCK);
    synth
}

fn play(synth: &mut Patched, key: u8, on: bool) {
    if on {
        synth.send_cc(0, 1, key);
        synth.send_cc(0, 11, 2 * (key - 47));
        synth.send_pitch_bend(0, 0, if key > 50 { 90 } else { 30 });
        synth.send_note_on(0, key, 70);
    } else {
        synth.send_note_off(0, key);
    }
}

/// Every port in one of five patches. There are many, so four tests share them.
fn conforms(which: usize) {
    Conformance::new(|| synth_with(&patch()), play)
        .also(|| synth_with(&mono()))
        .also(|| synth_with(&sequence()))
        .also(|| synth_with(&effects([9, 22, 14])))
        .also(|| {
            let mut state = effects([13, 5, 33]);
            let mut synth = synth_with(&state);
            // The FS1R takes the high band's shape from an edit only, not from a patch.
            let shape = Param::by_id("fx.eq.high_shape").unwrap();
            synth.send_midi(&state.set_param(shape, Target { part: 0, op: 0 }, 1));
            synth
        })
        .ids(include_str!("ids.txt"))
        .length(9600, BLOCK)
        .share(which, 4)
        .check()
        .unwrap_or_else(|problems| panic!("\n{problems}\nThe ids now:\n{}", id_list::<Patched>()));
}

#[test]
fn conforms_0() {
    conforms(0);
}

#[test]
fn conforms_1() {
    conforms(1);
}

#[test]
fn conforms_2() {
    conforms(2);
}

#[test]
fn conforms_3() {
    conforms(3);
}

/// The plugin's engine with its place in the studio, as the host runs it.
struct Slot {
    seat: Seat,
    engine: Plugin,
    shared: Arc<Shared>,
}

const HOST_BLOCK: usize = 128;

impl Slot {
    fn new(studio: &Studio, rate: f64, saved: Option<String>) -> Self {
        let shared = Arc::new(Shared::new());
        shared.push_state(&patch());
        let mut slot = Self {
            seat: Seat::default(),
            engine: Plugin::new(Arc::clone(&shared)),
            shared,
        };
        if let Some(saved) = saved {
            slot.seat.set(saved);
        }
        slot.engine.set_sample_rate(rate);
        slot.prepare(studio);
        slot
    }

    fn prepare(&mut self, studio: &Studio) {
        self.engine.join(&self.seat, || studio.clone(), HOST_BLOCK);
    }

    fn save(&self) -> String {
        self.seat.map(String::clone)
    }

    fn port(&self, port: &str) -> Address {
        Address {
            instance: self.panel().id(),
            port: port.to_owned(),
        }
    }

    fn panel(&self) -> Panel {
        self.seat.panel().unwrap()
    }
}

fn pair(studio: &Studio, rate: f64) -> Vec<Slot> {
    let mut slots: Vec<Slot> = (0..2).map(|_| Slot::new(studio, rate, None)).collect();
    hold(&mut slots);
    slots
}

/// Holds a key on every synth.
fn hold(slots: &mut [Slot]) {
    for slot in slots {
        // The patch goes in first.
        slot.engine.drain_commands();
        slot.engine.send_midi_direct(&[0x90, 48, 100]);
    }
}

/// Renders `blocks` buffers of all synths, and returns the left output of the last one.
fn run(slots: &mut [Slot], blocks: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for block in 0..blocks {
        for slot in &*slots {
            slot.panel().tick();
        }
        for slot in &mut *slots {
            let clock = Clock {
                song: (block * HOST_BLOCK) as f64,
                playing: true,
                tempo: 120.0,
            };
            slot.engine.xmod.follow(Moment {
                clock,
                macros: [0.0; 4],
            });
            let (mut left, mut right) = ([0.0; HOST_BLOCK], [0.0; HOST_BLOCK]);
            slot.engine.process_block(&mut left, &mut right);
            out.extend(left);
        }
    }
    out.as_chunks::<HOST_BLOCK>()
        .0
        .iter()
        .skip(slots.len() - 1)
        .step_by(slots.len())
        .flatten()
        .copied()
        .collect()
}

#[test]
fn an_operator_moves_the_filter_of_another_synth_and_the_project_remembers_it() {
    for rate in [44_100.0, 48_000.0, 96_000.0] {
        let plain = run(&mut pair(&Studio::loopback(), rate), 300);

        let mut slots = pair(&Studio::loopback(), rate);
        let (from, to) = (slots[0].port("op.1.v"), slots[1].port("part.1.cutoff"));
        slots[1].panel().tick();
        slots[1].panel().connect(from, to, 4.0).unwrap();
        assert_ne!(run(&mut slots, 300), plain, "at {rate}");
        let saved: Vec<String> = slots.iter().map(Slot::save).collect();

        let studio = Studio::loopback();
        let open = |saved: &String| Slot::new(&studio, rate, Some(saved.clone()));
        let mut slots: Vec<Slot> = saved.iter().map(open).collect();
        hold(&mut slots);
        assert_ne!(run(&mut slots, 300), plain, "at {rate}");
        assert_eq!(slots.iter().map(Slot::save).collect::<Vec<_>>(), saved);
    }
}

#[test]
fn a_synth_in_the_studio_without_routes_sounds_as_it_did_before() {
    for rate in [44_100.0, 48_000.0, 192_000.0] {
        let mut slots = pair(&Studio::loopback(), rate);
        let mut device = FsvrDevice::new();
        device.set_polyphony(64);
        device.set_filter_poly32(true);
        device.set_bend14(true);
        device.set_cutoff_glide(true);
        device.set_state(&patch());
        device.set_sample_rate(rate);
        device.send_note_on(0, 48, 100);
        let mut expected = vec![0.0; 100 * HOST_BLOCK];
        let mut right = expected.clone();
        for (l, r) in expected
            .chunks_mut(HOST_BLOCK)
            .zip(right.chunks_mut(HOST_BLOCK))
        {
            device.process(l, r);
        }
        assert!(expected.iter().any(|x| *x != 0.0));
        assert_eq!(run(&mut slots, 100), expected, "at {rate}");
    }
}

/// Everything that can be connected in a circle: a synth and itself, and two that modulate each
/// other.
#[test]
fn synths_in_a_loop_stay_within_limits_and_recover() {
    const LOOPS: [(&str, &str, f32); 8] = [
        ("op.1.v", "part.1.phase", 5.0),
        ("xmod.audio", "part.1.cutoff", 10.0),
        ("op.2.v", "part.1.pitch", 60.0),
        ("op.2.u", "part.2.formant_shift", 60.0),
        ("xmod.audio", "part.2.volume", 1.0),
        ("lfo1", "voice.lfo1.speed", 1.0),
        ("feg", "voice.filter.eg_t2", 1.0),
        ("xmod.audio", "fx.rev.return", 1.0),
    ];
    let loudest = |out: &[f32]| out.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    for with_itself in [true, false] {
        let play = || {
            let mut slots = pair(&Studio::loopback(), 44_100.0);
            slots[0].panel().tick();
            for (from, to, depth) in LOOPS {
                for i in 0..2 {
                    let source = if with_itself { i } else { 1 - i };
                    let route = (slots[source].port(from), slots[i].port(to));
                    slots[i].panel().connect(route.0, route.1, depth).unwrap();
                }
            }
            let looped = run(&mut slots, 400);
            let status = slots[0].panel().status();
            assert_eq!(status.len(), 2 * LOOPS.len());
            assert!(status.iter().all(|route| route.state == RouteState::Live));
            slots[0].panel().mute_all(true);
            slots[1].panel().mute_all(true);
            (looped, run(&mut slots, 400))
        };
        let (looped, after) = play();
        assert!(looped.iter().chain(&after).all(|x| x.is_finite()));
        assert!(loudest(&looped) < 8.0, "{}", loudest(&looped));
        // The key is still held, and the synth plays it.
        let end = loudest(&after[after.len() / 2..]);
        assert!(end > 0.001 && end < 2.0, "{end}");
        assert!(play() == (looped, after), "the same every time");
    }
}

#[test]
fn undo_in_the_host_goes_back_and_a_new_audio_format_keeps_the_place() {
    let studio = Studio::loopback();
    let mut slot = Slot::new(&studio, 48_000.0, None);
    let bare = slot.save();
    let (id, route) = (
        slot.panel().id(),
        (slot.port("lfo2"), slot.port("part.1.pan")),
    );
    slot.panel().connect(route.0, route.1, 0.5).unwrap();
    let routed = slot.save();

    slot.engine.set_sample_rate(96_000.0);
    slot.prepare(&studio);
    assert_eq!((slot.panel().id(), slot.save()), (id, routed));
    slot.seat.set(bare.clone());
    assert_eq!(
        slot.save(),
        bare,
        "the host may save before it prepares again"
    );
    slot.prepare(&studio);
    assert_eq!((slot.panel().id(), slot.save()), (id, bare));

    // Another project's synth: the engine is a new one too.
    let other = Slot::new(&Studio::loopback(), 48_000.0, None).save();
    slot.seat.set(other.clone());
    slot.prepare(&studio);
    assert_eq!(slot.save(), other);
    assert_ne!(slot.panel().id(), id);
    // A project from before XMOD, or a damaged one, still opens.
    slot.seat.set("nonsense".to_owned());
    slot.prepare(&studio);
    assert_eq!(slot.panel().routes().len(), 0);
}

#[test]
fn a_seat_that_was_never_prepared_saves_nothing_and_has_no_page() {
    let seat = Seat::default();
    assert_eq!(seat.map(String::clone), "");
    assert!(seat.panel().is_none());
}

/// The gate is a source that the SDK makes from the notes, so it shows which notes it was told of.
#[test]
fn every_way_to_play_and_to_stop_opens_and_closes_the_gate() {
    type Step = (&'static str, fn(&mut Slot));
    let start: [Step; 2] = [
        ("a key", |slot| {
            slot.engine.send_midi_direct(&[0x90, 48, 100]);
        }),
        ("audition", |slot| {
            slot.shared.push_cmd(EngineCmd::Audition(true));
        }),
    ];
    let stop: [Step; 6] = [
        ("nothing", |_| ()),
        ("panic", |slot| slot.shared.push_cmd(EngineCmd::AllNotesOff)),
        ("all notes off", |slot| {
            slot.engine.send_midi_direct(&[0xB0, 123, 0]);
        }),
        ("the key", |slot| {
            slot.engine.send_midi_direct(&[0x90, 48, 0]);
        }),
        ("audition", |slot| {
            slot.shared.push_cmd(EngineCmd::Audition(false));
        }),
        ("another engine", |slot| {
            slot.shared
                .push_cmd(EngineCmd::SwapDevice(FsvrDevice::new()));
        }),
    ];
    let gate = |start: fn(&mut Slot), stop: fn(&mut Slot)| {
        let mut slots = pair(&Studio::loopback(), 44_100.0);
        slots[0].engine.send_midi_direct(&[0x80, 48, 0]);
        let (from, to) = (slots[0].port("xmod.gate"), slots[1].port("part.1.volume"));
        slots[1].panel().tick();
        slots[1].panel().connect(from, to, 1.0).unwrap();
        run(&mut slots, 10);
        start(&mut slots[0]);
        run(&mut slots, 10);
        stop(&mut slots[0]);
        run(&mut slots, 10);
        slots[1].panel().tick();
        slots[1].panel().status()[0].level > 0.0
    };
    assert!(!gate(|_| (), |_| ()));
    for (how, start) in start {
        for (end, stop) in stop {
            let stays = match end {
                "nothing" => true,
                "the key" => how != "a key",
                _ => false,
            };
            assert_eq!(gate(start, stop), stays, "{how}, then {end}");
        }
    }
}

#[test]
fn the_page_draws_in_the_skin_of_the_synth() {
    let mut slots = pair(&Studio::loopback(), 48_000.0);
    let (from, to) = (slots[0].port("lfo1"), slots[1].port("part.1.cutoff"));
    slots[1].panel().tick();
    slots[1].panel().connect(from, to, 4.0).unwrap();
    let ctx = egui::Context::default();
    zerosize_ui::install(&ctx, crate::params::fs1r_skin());
    let size = egui::vec2(metrics::CANVAS_W, metrics::CANVAS_H);
    let canvas = Rect::from_min_size(egui::Pos2::ZERO, size);
    let mut shown = false;
    for _ in 0..3 {
        let input = egui::RawInput {
            screen_rect: Some(canvas),
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                slots[1].seat.readouts(ui);
                slots[1].seat.tools(ui);
                shown = slots[1].seat.show(ui, metrics::content_rect(canvas));
            });
        });
        let texts = output.shapes.iter().filter_map(|s| match &s.shape {
            egui::Shape::Text(text) => Some(text.galley.text()),
            _ => None,
        });
        let texts: Vec<_> = texts.collect();
        for text in ["2 SYNTHS", "THIS SYNTH", "LFO 1", "MUTE ALL ROUTES"] {
            assert!(shown && texts.contains(&text), "{text}: {texts:?}");
        }
        // egui wants to see that they were taken.
        output.textures_delta.clear();
    }
    // Dropping the page and the panel is what takes a synth out of the studio.
    let first = slots.swap_remove(0);
    drop(slots);
    first.panel().tick();
    assert_eq!(first.panel().instances().len(), 1);
    assert_eq!(Arc::strong_count(&first.seat.0), 1);
}
