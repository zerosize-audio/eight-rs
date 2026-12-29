// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The parameters the igfx randomizer sets, and how it reads and writes them in a patch.
//!
//! The list is taken from [`crate::fs1r_params`]: every parameter that shapes the sound of a part
//! or of the effects. It leaves out what belongs to the player's setup or needs data that isn't
//! there:
//!
//! - the system settings, and channels, note reserve, key and velocity limits, bend range;
//! - volume and pan of the performance and the part, which are the mix;
//! - the controller sets and the operators' bias senses, which only answer to those;
//! - formant sequences, which come from an EPROM or a file.
//!
//! `examples/igfx_harness.rs` writes the list to `igfx/param_manifest.json` for the training, and
//! uses the same functions to render, so the training hears what the plugin plays.

use std::sync::LazyLock;

use crate::fs1r_params::{Block, PARAMS, Page, Param, Target, View};
use crate::patch::Fs1rState;
use crate::sysex::decode_algorithm;

/// The number of values in a preset.
pub const IGFX_PARAM_COUNT: usize = 712;

/// FNV-1a 64-bit hash of the parameter list, which the model file has too.
pub const IGFX_SCHEMA_HASH: u64 = 0x75A9_68F0_27C8_7CF1;

/// UI scope labels, by scope number.
pub const IGFX_SCOPES: [&str; 4] = ["ALL", "OPS", "FILTER", "FX"];

/// How a value is stored in a preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    /// 0 or 1.
    Switch,
    /// One of a few things without an order: its place in the list.
    Choice,
    /// The place in the range.
    Steps,
    /// The place in the range from 0 to 1, for effect parameters, whose range depends on the
    /// effect type.
    Fraction,
}

/// One value of a preset.
#[derive(Debug)]
pub struct Slot {
    pub param: &'static Param,
    /// The operator, for operator parameters.
    pub op: usize,
    /// 1 to 3, see [`IGFX_SCOPES`].
    pub scope: u8,
    pub kind: SlotKind,
    /// The number of values, or 0 for a [`SlotKind::Fraction`].
    pub count: usize,
}

impl Slot {
    #[must_use]
    pub fn id(&self) -> String {
        match self.param.block {
            Block::Operator => self
                .param
                .id
                .replacen("op.", &format!("op{}.", self.op + 1), 1),
            _ => self.param.id.to_owned(),
        }
    }

    const fn at(&self, part: usize) -> Target {
        Target { part, op: self.op }
    }

    fn read(&self, state: &Fs1rState, part: usize) -> f32 {
        let Some(view) = self.param.view(state) else {
            return 0.5; // an effect parameter that the current type doesn't have
        };
        let index = view.index(state.param(self.param, self.at(part))) as f32;
        if self.kind == SlotKind::Fraction {
            index / last(&view)
        } else {
            index
        }
    }

    fn write(&self, state: &mut Fs1rState, part: usize, value: f32) {
        let value = if value.is_finite() {
            value.max(0.0)
        } else {
            0.0
        };
        let stored = self.param.view(state).map_or(0, |view| {
            let place = if self.kind == SlotKind::Fraction {
                value * last(&view)
            } else {
                value
            };
            view.value(place.round() as usize)
        });
        state.set_param(self.param, self.at(part), stored);
    }
}

fn last(view: &View) -> f32 {
    (view.count() - 1).max(1) as f32
}

/// The scope of a parameter, or `None` if the randomizer leaves it alone.
fn scope(param: &Param) -> Option<u8> {
    let id = param.id;
    let name = id.rsplit('.').next().unwrap_or(id);
    match param.page {
        Page::System | Page::Performance | Page::Controllers => None,
        Page::Effects => Some(3),
        Page::Part => match name {
            "dry" | "var_send" | "rev_send" | "ins_sw" => Some(3),
            "filter_sw" | "cutoff" | "resonance" | "filter_eg" | "lfo1_rate" | "lfo1_pmod"
            | "lfo1_delay" | "lfo2_rate" | "lfo2_depth" => Some(2),
            "poly" | "priority" | "note_shift" | "detune" | "vn_balance" | "vel_depth"
            | "vel_offset" | "porta" | "porta_mode" | "porta_time" | "pan_scaling" | "pan_lfo"
            | "attack" | "decay" | "release" | "formant" | "fm" | "peg_init" | "peg_attack"
            | "peg_release_level" | "peg_release" => Some(1),
            _ => None,
        },
        Page::Voice => match name {
            "category" | "fseq_sw" => None,
            _ if id.starts_with("voice.filter") || id.starts_with("voice.lfo") => Some(2),
            _ => Some(1),
        },
        Page::Voiced | Page::Unvoiced => match name {
            "fseq_track" | "bw_bias" | "freq_bias" | "eg_bias" => None,
            _ => Some(1),
        },
    }
}

/// The places of a scope's values in a preset.
#[must_use]
pub fn scope_range(scope: u8) -> std::ops::Range<usize> {
    SLOTS.partition_point(|s| s.scope < scope)..SLOTS.partition_point(|s| s.scope <= scope)
}

/// The values of a preset, in order.
pub static SLOTS: LazyLock<Vec<Slot>> = LazyLock::new(|| {
    let plain = Fs1rState::blank();
    let mut slots = Vec::new();
    for param in &PARAMS {
        let Some(scope) = scope(param) else { continue };
        let is_fx_value = param.name.starts_with("Param ");
        let ops = if param.block == Block::Operator { 8 } else { 1 };
        for op in 0..ops {
            let (kind, count) = match param.view(&plain) {
                _ if is_fx_value => (SlotKind::Fraction, 0),
                Some(view) => match view.count() {
                    2 => (SlotKind::Switch, 2),
                    count if view.is_choice() => (SlotKind::Choice, count),
                    count => (SlotKind::Steps, count),
                },
                None => continue,
            };
            slots.push(Slot {
                param,
                op,
                scope,
                kind,
                count,
            });
        }
    }
    // The meaning of an effect's parameters depends on its type, so the types come first.
    slots.sort_by_key(|s| {
        let is_type = s.scope == 3 && matches!(s.param.id.rsplit_once('.'), Some((_, "type")));
        (s.scope, s.op, !is_type)
    });
    slots
});

/// Read the preset values from a part and the effects.
#[must_use]
pub fn extract_igfx_params(state: &Fs1rState, part: usize) -> Vec<f32> {
    SLOTS.iter().map(|slot| slot.read(state, part)).collect()
}

/// Write preset values to a part and the effects. `scope_id` limits it to one of [`IGFX_SCOPES`].
pub fn apply_igfx_params_scoped(state: &mut Fs1rState, part: usize, values: &[f32], scope_id: u8) {
    if values.len() < IGFX_PARAM_COUNT {
        return;
    }
    for (slot, &value) in SLOTS.iter().zip(values) {
        if scope_id == 0 || slot.scope == scope_id {
            slot.write(state, part, value);
        }
    }
    if scope_id <= 1 {
        make_audible(state, part);
    }
}

/// Turn up a carrier if no operator can be heard.
fn make_audible(state: &mut Fs1rState, part: usize) {
    const LEVEL: usize = 22;
    const NOISE_LEVEL: usize = 46;
    let carriers = decode_algorithm(usize::from(state.voice(part, 0x2C))).carriers;
    let is_carrier = |op: &usize| carriers & (1 << op) != 0;
    let quiet = |level: u8| level < 40;
    let silent = (0..8)
        .filter(is_carrier)
        .all(|op| quiet(state.op(part, op, LEVEL)))
        && (0..8).all(|op| quiet(state.op(part, op, NOISE_LEVEL)));
    if silent && let Some(op) = (0..8).find(is_carrier) {
        state.set_op(part, op, LEVEL, 92);
    }
}

/// The parameter list in the format of the training tools.
#[must_use]
pub fn manifest_json() -> String {
    let plain = extract_igfx_params(&Fs1rState::blank(), 0);
    let params: Vec<_> = SLOTS
        .iter()
        .zip(plain)
        .map(|(slot, default)| {
            let (kind, max) = match slot.kind {
                SlotKind::Switch => ("switch", 1),
                SlotKind::Choice => ("enum", slot.count - 1),
                SlotKind::Steps => ("integer", slot.count - 1),
                SlotKind::Fraction => ("continuous", 1),
            };
            format!(
                "    {{\"id\": \"{}\", \"name\": \"{}\", \"kind\": \"{kind}\", \"min\": 0, \
                 \"max\": {max}, \"default\": {default}, \"scope\": \"{}\", \"scope_id\": {}, \
                 \"randomize\": true, \"role\": \"{}\"}}",
                slot.id(),
                slot.param.name,
                IGFX_SCOPES[usize::from(slot.scope)],
                slot.scope,
                slot.param.section.to_lowercase(),
            )
        })
        .collect();
    format!(
        "{{\n  \"synth\": \"eight\",\n  \"plugin_crate\": \"eight-plugin\",\n  \
         \"core_crate\": \"eight-core\",\n  \"polyphony\": 32,\n  \"sample_rate\": 48000,\n  \
         \"requires_byo_firmware\": false,\n  \
         \"scopes\": [\"ALL\", \"OPS\", \"FILTER\", \"FX\"],\n  \"params\": [\n{}\n  ]\n}}\n",
        params.join(",\n")
    )
}
