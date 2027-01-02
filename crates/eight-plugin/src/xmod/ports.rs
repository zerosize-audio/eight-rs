// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Everything that the synth shares, and why it does not share the rest.
//!
//! The destinations come from the FS1R's parameter table, so a parameter can't be left out. Projects
//! store the ids, so they never change. `ids.txt` lists them.

use std::sync::LazyLock;

use eight_core::fs1r_params::{Block, PARAMS, Page, Param};
use eight_core::modulation::{Input, Output};
use zerosize_xmod::{DestInfo, Fold, PortId, Ports, Rate, Scope, Share, SourceInfo, Unit};

/// What the others hear, by its place in [`SOURCES`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Source(usize);

/// What the others can move, by its place in [`DESTS`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Dest(usize);

const SOURCE_COUNT: usize = 4 * 8 + 4 + 5;
const DEST_COUNT: usize = {
    let mut count = 4 * NEW_INPUTS.len() + HOST.len();
    let mut i = 0;
    while i < PARAMS.len() {
        count += copies(PARAMS[i].block);
        i += 1;
    }
    count
};

/// How often a block's parameters exist here. A voice has the same ports whatever part plays it.
const fn copies(block: Block) -> usize {
    match block {
        Block::Part => 4,
        Block::Operator => 8,
        Block::System | Block::Performance | Block::Voice => 1,
    }
}

impl Ports for Source {
    const ALL: &'static [Self] = &{
        let mut all = [Self(0); SOURCE_COUNT];
        let mut i = 0;
        while i < all.len() {
            all[i] = Self(i);
            i += 1;
        }
        all
    };

    fn index(self) -> usize {
        self.0
    }
}

impl Ports for Dest {
    const ALL: &'static [Self] = &{
        let mut all = [Self(0); DEST_COUNT];
        let mut i = 0;
        while i < all.len() {
            all[i] = Self(i);
            i += 1;
        }
        all
    };

    fn index(self) -> usize {
        self.0
    }
}

/// Where a destination's offset goes.
#[derive(Clone, Copy, Debug)]
pub enum Socket {
    /// Into the sound of a part.
    Input(Input, usize),
    /// Onto a parameter: of one part, or of every part's voice.
    Param {
        param: &'static Param,
        part: Option<usize>,
        op: usize,
    },
    /// Nowhere.
    None,
}

pub struct DestPort {
    pub socket: Socket,
    pub share: Share<DestInfo>,
}

pub struct SourcePort {
    pub output: Output,
    pub info: SourceInfo,
}

/// The inputs that no parameter of the FS1R has: id, name, unit and depth.
const NEW_INPUTS: [(Input, &str, &str, Unit, f32); 3] = [
    (Input::Pitch, "pitch", "PITCH", Unit::Semitones, 60.0),
    (Input::Phase, "phase", "PHASE", Unit::Cycles, 5.0),
    (
        Input::Formant,
        "formant_shift",
        "FORMANT SHIFT",
        Unit::Semitones,
        60.0,
    ),
];

const KNOB: &str = "it sends a controller to the patch, and what that moves is a port";
const MACRO: &str = "it does nothing here, and every synth can already follow it as a source";

/// The parameters of the plugin itself.
const HOST: [(&str, &str); 13] = [
    ("knob1", KNOB),
    ("knob2", KNOB),
    ("knob3", KNOB),
    ("knob4", KNOB),
    ("cutoff", KNOB),
    ("reso", KNOB),
    ("formant", KNOB),
    ("fm_depth", KNOB),
    ("fx_bypass", CHOICE),
    ("macro1", MACRO),
    ("macro2", MACRO),
    ("macro3", MACRO),
    ("macro4", MACRO),
];

const CHOICE: &str = "a choice between things, with nothing in between";
const INSTRUMENT: &str = "a setting of the instrument, which no sound depends on";
const TUNING: &str =
    "it moves the pitch of all four parts by the same, and each part's pitch is a port";
const MIDI: &str = "it says which MIDI reaches the part, and an end of a note could miss it";

const UNUSED: &str = "no type of this effect uses it";
const RESERVE: &str =
    "it says whose notes end when there are too many, which is no part of the sound";

/// Why a parameter is not shared, if it isn't.
fn kept(param: &Param) -> Option<&'static str> {
    let id = param.id;
    let ends = |ends: &[&str]| ends.iter().any(|end| id.ends_with(end));
    match param.block {
        Block::System if ends(&["tune", "note_shift"]) => return Some(TUNING),
        Block::System => return Some(INSTRUMENT),
        _ => {}
    }
    if ends(&["rcv_max", "rcv_ch"]) {
        return Some(MIDI);
    }
    if ends(&["note_reserve"]) {
        return Some(RESERVE);
    }
    // These read as names of things, but go from low to high, or from left to right.
    let is_amount = ends(&[".pan", "note_low", "note_high", "key_point", "ls_break"]);
    // An effect's parameters mean something else in every type.
    let is_effect = param.block == Block::Performance && (80..168).contains(&param.offset);
    let types = 0..eight_core::fs1r_params::INSERTION_PARAMS.len() as u8;
    if is_effect
        && types
            .into_iter()
            .all(|t| param.view_under([t; 3]).is_none())
    {
        return Some(UNUSED);
    }
    // Numbers of things.
    let is_number = ends(&[
        "_curve",
        "fseq_track",
        "voice.alg",
        "part.program",
        "fseq.part",
    ]) || id.contains("_ctrl.") && id.rsplit('.').next() == Some("op");
    let is_word = || param.view_under([0; 3]).is_some_and(|v| v.is_choice());
    (is_number || !is_amount && !is_effect && is_word()).then_some(CHOICE)
}

/// Text that stays. It is made once in a process.
fn keep(text: String) -> &'static str {
    text.leak()
}

/// The FS1R's own hooks for these are too coarse for sound: the engine takes them itself.
fn input(param: &Param) -> Option<(Input, Unit, f32)> {
    match param.id {
        "part.cutoff" => Some((Input::Cutoff, Unit::Octaves, 10.0)),
        "part.volume" => Some((Input::Level, Unit::Gain, 1.0)),
        "part.pan" => Some((Input::Pan, Unit::Normalized, 1.0)),
        _ => None,
    }
}

fn param_port(param: &'static Param, copy: usize) -> DestPort {
    let n = copy + 1;
    let (id, group) = match param.block {
        Block::Part => (
            param.id.replacen("part.", &format!("part.{n}."), 1),
            format!("PART {n}"),
        ),
        Block::Operator => {
            let kind = if param.page == Page::Unvoiced {
                "N"
            } else {
                "V"
            };
            let id = param.id.replacen("op.", &format!("op.{n}."), 1);
            (id, format!("OP {n} {kind}"))
        }
        Block::Voice if param.section == "COMMON" => (param.id.to_owned(), "VOICE".to_owned()),
        Block::Performance if param.page == Page::Performance => {
            let group = if param.id.starts_with("fseq") {
                "FSEQ"
            } else {
                "PERFORMANCE"
            };
            (param.id.to_owned(), group.to_owned())
        }
        _ => (param.id.to_owned(), param.section.to_owned()),
    };
    let id = PortId(keep(id));
    let taken = input(param);
    let socket = match (taken, param.block) {
        (Some((input, ..)), _) => Socket::Input(input, copy),
        (None, Block::Part) => Socket::Param {
            param,
            part: Some(copy),
            op: 0,
        },
        (None, _) => Socket::Param {
            param,
            part: None,
            op: copy,
        },
    };
    if let Some(why) = kept(param) {
        return DestPort {
            socket: Socket::None,
            share: Share::NotShared { id, why },
        };
    }
    let (unit, max_depth) = taken.map_or((Unit::Normalized, 1.0), |(_, unit, depth)| (unit, depth));
    let share = Share::Shared(DestInfo {
        id,
        group: keep(group),
        name: keep(param.name.to_uppercase()),
        rate: if taken.is_some() {
            Rate::Audio
        } else {
            Rate::Control
        },
        scope: Scope::Global,
        unit,
        max_depth,
    });
    DestPort { socket, share }
}

/// Every destination: first what one reaches for first, part by part, then what is not shared.
pub static DESTS: LazyLock<Vec<DestPort>> = LazyLock::new(|| {
    let mut ports = Vec::with_capacity(DEST_COUNT);
    let block = |block: Block| PARAMS.iter().filter(move |p| p.block == block);
    for part in 0..4 {
        // The cutoff, the level and the pan, then the inputs that the FS1R doesn't have.
        let taken = |p: &&Param| input(p).is_some();
        ports.extend(
            block(Block::Part)
                .filter(taken)
                .map(|p| param_port(p, part)),
        );
        ports.extend(
            NEW_INPUTS.map(|(input, id, name, unit, max_depth)| DestPort {
                socket: Socket::Input(input, part),
                share: Share::Shared(DestInfo {
                    id: PortId(keep(format!("part.{}.{id}", part + 1))),
                    group: keep(format!("PART {}", part + 1)),
                    name,
                    rate: Rate::Audio,
                    scope: Scope::Global,
                    unit,
                    max_depth,
                }),
            }),
        );
        let others = block(Block::Part).filter(|p| input(p).is_none());
        ports.extend(others.map(|p| param_port(p, part)));
    }
    ports.extend(block(Block::Voice).map(|p| param_port(p, 0)));
    for op in 0..8 {
        ports.extend(block(Block::Operator).map(|p| param_port(p, op)));
    }
    ports.extend(block(Block::Performance).map(|p| param_port(p, 0)));
    ports.extend(block(Block::System).map(|p| param_port(p, 0)));
    ports.extend(HOST.map(|(id, why)| DestPort {
        socket: Socket::None,
        share: Share::NotShared {
            id: PortId(id),
            why,
        },
    }));
    ports.sort_by_key(|port| port.share.shared().is_none());
    assert_eq!(ports.len(), DEST_COUNT);
    ports
});

/// Every source.
pub static SOURCES: LazyLock<Vec<SourcePort>> = LazyLock::new(|| {
    let slow = |output, id: String, group: &str, name: &str, bipolar, glide_ms| SourcePort {
        output,
        info: SourceInfo {
            id: PortId(keep(id)),
            group: keep(group.to_owned()),
            name: keep(name.to_owned()),
            rate: Rate::Control,
            scope: Scope::Voice,
            fold: Fold::Newest,
            glide_ms,
            bipolar,
        },
    };
    let audio = |output, id: String, group: &str, name: &str, scope| {
        let port = slow(output, id, group, name, true, 0.0);
        SourcePort {
            info: SourceInfo {
                rate: Rate::Audio,
                fold: Fold::Sum,
                scope,
                ..port.info
            },
            ..port
        }
    };
    // The engine moves these 192 times a second.
    let tick = 5.0;
    let mut ports = vec![
        slow(Output::Lfo1, "lfo1".into(), "LFO", "LFO 1", true, tick),
        slow(Output::Lfo2, "lfo2".into(), "LFO", "LFO 2", true, tick),
        slow(Output::PitchEg, "peg".into(), "ENV", "PITCH EG", true, tick),
        slow(
            Output::FilterEg,
            "feg".into(),
            "ENV",
            "FILTER EG",
            true,
            1.0,
        ),
        slow(Output::Fseq, "fseq".into(), "FSEQ", "POSITION", false, 0.0),
    ];
    for part in 0..4 {
        let (n, output) = (part + 1, Output::Part(part));
        let (id, name) = (format!("part.{n}"), format!("PART {n}"));
        ports.push(audio(output, id, "PART", &name, Scope::Global));
    }
    for op in 0..8 {
        let n = op + 1;
        let (v, u) = (format!("op.{n}.v"), format!("op.{n}.u"));
        let (voiced, noise) = (format!("OP {n} V"), format!("OP {n} N"));
        ports.push(audio(
            Output::Voiced(op),
            v.clone(),
            &voiced,
            "OUT",
            Scope::Voice,
        ));
        ports.push(slow(
            Output::VoicedEg(op),
            v + ".eg",
            &voiced,
            "EG",
            false,
            1.0,
        ));
        ports.push(audio(
            Output::Unvoiced(op),
            u.clone(),
            &noise,
            "OUT",
            Scope::Voice,
        ));
        ports.push(slow(
            Output::UnvoicedEg(op),
            u + ".eg",
            &noise,
            "EG",
            false,
            1.0,
        ));
    }
    assert_eq!(ports.len(), SOURCE_COUNT);
    ports
});

/// Every parameter that there is: the FS1R's, and the plugin's own.
pub fn inventory() -> Vec<String> {
    use nice_plug::prelude::Params;
    let own = crate::params::EightParams::default().param_map();
    let patch = PARAMS.iter().flat_map(|p| {
        (0..copies(p.block))
            .map(move |copy| param_port(p, copy).share)
            .map(|share| match share {
                Share::Shared(info) => info.id.0.to_owned(),
                Share::NotShared { id, .. } => id.0.to_owned(),
            })
    });
    own.into_iter().map(|(id, ..)| id).chain(patch).collect()
}
