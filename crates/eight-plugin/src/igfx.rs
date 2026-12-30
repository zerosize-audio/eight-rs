// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The randomizer: [`zerosize_randomize`] with the FS1R's parameter list, its trained model and its own
//! limits.
//!
//! Runs on the UI thread, never in the audio `process()` callback.

use std::sync::LazyLock;

use eight_core::Fs1rState;
use eight_core::igfx_map::{
    IGFX_SCHEMA_HASH, SLOTS, apply_igfx_params_scoped, extract_igfx_params,
};
pub use zerosize_randomize::*;

/// The trained model.
pub const MODEL_BYTES: &[u8] = include_bytes!("../assets/igfx-eight.igfx");

/// The model, for the parameters of [`eight_core::igfx_map`].
#[must_use]
pub fn load_model() -> IgfxModel {
    let synth = IgfxSynth {
        schema_hash: IGFX_SCHEMA_HASH,
        slots: 128,
        racks: 8,
        octaves: &*NOTE_SHIFTS,
        neutral: &*PITCH_SETTLES,
        limits,
    };
    IgfxModel::from_bytes(MODEL_BYTES, synth).expect("the embedded model fits the parameters")
}

/// Where a parameter is among the values of a preset.
fn place(id: &str) -> usize {
    SLOTS
        .iter()
        .position(|slot| slot.param.id == id)
        .unwrap_or_else(|| panic!("the presets have {id}"))
}

/// The types that play a pitch, by number: SYNTH, BASS, PAD, LEAD, KEYS and SEQUENCE.
const PITCHED: &[usize] = &[0, 1, 2, 3, 4, 6];
/// The same and AMBIENT.
const PITCHED_AND_AMBIENT: &[usize] = &[0, 1, 2, 3, 4, 6, 7];

/// The note shifts of the part and of the voice stay at whole octaves.
static NOTE_SHIFTS: LazyLock<[OctaveParam; 2]> = LazyLock::new(|| {
    let octaves = |id, categories| OctaveParam {
        index: place(id),
        center: 0.0,
        step: 12.0,
        categories,
    };
    [
        octaves("part.note_shift", PITCHED_AND_AMBIENT),
        octaves("voice.note_shift", PITCHED),
    ]
});

/// The last level of the pitch envelope is no shift: held notes stay there.
static PITCH_SETTLES: LazyLock<[NeutralParam; 1]> = LazyLock::new(|| {
    [NeutralParam {
        index: place("voice.peg.l3"),
        value: 50.0,
        within: 0.0,
        categories: PITCHED,
    }]
});

/// How far a kick's parameters may go up: every operator starts with the hit and ends in silence, soon
/// enough for nothing to swell up or ring on under or after it.
static KICK_LIMITS: LazyLock<Vec<(usize, f32)>> = LazyLock::new(|| {
    let limit = |id: &str| match id {
        "part.decay" | "part.release" => Some(64.0), // the middle: as long as the operators say
        _ => match id.strip_prefix("op.")?.split_once('.')?.1 {
            "eg_l3" | "eg_l4" => Some(0.0),
            // A slow start would swell up after the hit.
            "eg_t1" => Some(25.0),
            "eg_hold" => Some(5.0),
            "eg_t2" | "eg_t3" | "eg_t4" => Some(46.0),
            _ => None,
        },
    };
    let limits = SLOTS.iter().enumerate();
    limits
        .filter_map(|(i, slot)| Some((i, limit(slot.param.id)?)))
        .collect()
});

/// The release times of a pad's operators and noise, and the levels they release to.
static PAD_RELEASES: LazyLock<(Vec<usize>, Vec<usize>)> = LazyLock::new(|| {
    let all = |end: &str| {
        let slots = SLOTS.iter().enumerate();
        slots
            .filter(|(_, slot)| slot.param.id.starts_with("op") && slot.param.id.ends_with(end))
            .map(|(i, _)| i)
            .collect()
    };
    (all(".eg_t4"), all(".eg_l4"))
});

/// The shortest and the longest release of a pad's operators: it fades slowly, but it does end.
const PAD_RELEASE: (f32, f32) = (58.0, 68.0);

/// What would give a held note a rhythm of its own, and its neutral value. **SEQUENCE** makes sounds to
/// play sequences with, and the rhythm is up to the sequencer.
static STILL: LazyLock<Vec<(usize, f32)>> = LazyLock::new(|| {
    let still = |id: &str| match id {
        "voice.lfo1.pitch" | "voice.lfo1.amp" | "voice.lfo1.freq" | "voice.filter.lfo1"
        | "voice.filter.lfo2" | "part.pan_lfo" | "part.var_send" => Some(0.0),
        "part.lfo1_pmod" | "part.lfo2_depth" => Some(64.0), // the middle
        _ => None,
    };
    let slots = SLOTS.iter().enumerate();
    slots
        .filter_map(|(i, slot)| Some((i, still(slot.param.id)?)))
        .collect()
});

/// The sends to the reverb and the variation effect. A bass has neither, or its low end blurs.
static SENDS: LazyLock<[usize; 2]> =
    LazyLock::new(|| ["part.rev_send", "part.var_send"].map(place));

/// Kicks get [`KICK_LIMITS`], basses stay dry, pads fade slowly, and sounds for sequences stay [`STILL`].
fn limits(category: IgfxCategory, values: &mut [f32]) {
    match category {
        IgfxCategory::Kick => {
            for &(i, limit) in KICK_LIMITS.iter() {
                values[i] = values[i].min(limit);
            }
        }
        IgfxCategory::Pad => {
            let (times, levels) = &*PAD_RELEASES;
            let (shortest, longest) = PAD_RELEASE;
            for &i in times {
                values[i] = values[i].clamp(shortest, longest);
            }
            for &i in levels {
                values[i] = 0.0; // silence in the end
            }
        }
        IgfxCategory::Sequence => {
            for &(i, still) in STILL.iter() {
                values[i] = still;
            }
        }
        IgfxCategory::Bass => {
            for &i in SENDS.iter() {
                values[i] = 0.0;
            }
        }
        _ => {}
    }
}

/// Applies one stratified anti-repeat IGFX generation onto `patch` for `part`, respecting
/// `amount` (`0.0..=1.0`) and `scope_id` (`0=ALL, 1=OPS, 2=FILTER, 3=FX`). A whole new sound, at full
/// amount in all scopes, turns the other parts off, or the old sound would play on under it.
#[allow(clippy::too_many_arguments)]
pub fn apply_igfx_to_patch_stratified(
    model: &IgfxModel,
    patch: &mut Fs1rState,
    part: usize,
    category: IgfxCategory,
    amount: f32,
    scope_id: u8,
    deck: &mut IgfxDeck,
    rng: &mut IgfxRng,
) -> bool {
    if amount <= 0.0 {
        return false;
    }
    let current = extract_igfx_params(patch, part);
    let blended =
        model.generate_blended_stratified(category, amount, scope_id, &current, deck, rng);
    apply_igfx_params_scoped(patch, part, &blended, scope_id);
    if scope_id == 0 && amount >= 0.999 {
        patch.solo_part(part);
    }
    true
}

/// Applies one IGFX generation onto `patch` for `part`, respecting `amount` (`0.0..=1.0`)
/// and `scope_id` (`0=ALL, 1=OPS, 2=FILTER, 3=FX`). Returns `false` if `amount <= 0.0`.
pub fn apply_igfx_to_patch(
    model: &IgfxModel,
    patch: &mut Fs1rState,
    part: usize,
    category: IgfxCategory,
    amount: f32,
    scope_id: u8,
    rng: &mut IgfxRng,
) -> bool {
    if amount <= 0.0 {
        return false;
    }
    let current = extract_igfx_params(patch, part);
    let blended = model.generate_blended(category, amount, scope_id, &current, rng);
    apply_igfx_params_scoped(patch, part, &blended, scope_id);
    if scope_id == 0 && amount >= 0.999 {
        patch.solo_part(part);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitched_types_have_the_right_numbers() {
        use IgfxCategory::{Ambient, Bass, Keys, Lead, Pad, Sequence, Synth};
        let pitched = [Synth, Bass, Pad, Lead, Keys, Sequence];
        assert_eq!(PITCHED, pitched.map(IgfxCategory::index));
        assert_eq!(PITCHED_AND_AMBIENT.last(), Some(&Ambient.index()));
    }
}
