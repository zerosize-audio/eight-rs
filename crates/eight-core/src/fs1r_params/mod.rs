// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Every parameter of the FS1R: where it is in the memory, its range, and how its values read.
//!
//! [`PARAMS`] has each parameter once. A part, voice or operator parameter exists in every part or
//! operator, so [`Fs1rState::param`] and [`Fs1rState::set_param`] take a [`Target`] too.

mod table;

use std::borrow::Cow;

use crate::patch::{Fs1rState, PART_LEN, PART_OFFSET};
pub use table::{INSERTION_PARAMS, PARAMS, REVERB_PARAMS, VARIATION_PARAMS};

/// A group of parameters that are edited together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    System,
    Performance,
    Controllers,
    Effects,
    Part,
    Voice,
    Voiced,
    Unvoiced,
}

/// The block of memory a parameter is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    System,
    /// The performance's common and effect bytes.
    Performance,
    Part,
    Voice,
    Operator,
}

/// The part (0-3) and the operator (0-7) to read or change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    pub part: usize,
    pub op: usize,
}

#[derive(Debug)]
pub struct Param {
    pub page: Page,
    pub section: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    pub block: Block,
    pub offset: u16,
    /// The lowest bit and the number of bits within the byte, or within the 14-bit value.
    pub shift: u8,
    pub width: u8,
    /// Two bytes of 7 bits, the high one first.
    pub wide: bool,
    /// The range of the stored value.
    pub min: u16,
    pub max: u16,
    /// The stored value that reads 0.
    pub centre: i16,
    /// The stored value has this many steps to a displayed unit.
    pub scale: u16,
    /// The stored values, where some between `min` and `max` are not used.
    pub codes: &'static [u16],
    /// The name of each value.
    pub labels: &'static [&'static str],
}

/// What an effect type uses one of its block's 16 parameters for.
#[derive(Debug)]
pub struct FxParam {
    pub name: &'static str,
    pub min: u16,
    pub max: u16,
    /// The name of each value. Without them, the value is in tenths of a millisecond.
    pub labels: &'static [&'static str],
}

/// A parameter as it is now. The meaning of an effect's parameters depends on the effect type.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub name: &'static str,
    pub min: u16,
    pub max: u16,
    centre: i16,
    scale: u16,
    codes: &'static [u16],
    labels: &'static [&'static str],
}

impl View {
    /// The number of values.
    #[must_use]
    pub const fn count(&self) -> usize {
        if self.codes.is_empty() {
            (self.max - self.min) as usize + 1
        } else {
            self.codes.len()
        }
    }

    /// The place of a stored value among the values, the nearest one if it isn't valid.
    #[must_use]
    pub fn index(&self, value: u16) -> usize {
        if self.codes.is_empty() {
            usize::from(value.clamp(self.min, self.max) - self.min)
        } else {
            let at = self.codes.partition_point(|&code| code < value);
            at.min(self.codes.len() - 1)
        }
    }

    /// The stored value at a place, the last one if there are fewer.
    #[must_use]
    pub fn value(&self, index: usize) -> u16 {
        let index = index.min(self.count() - 1);
        self.codes
            .get(index)
            .copied()
            .unwrap_or(self.min + index as u16)
    }

    /// Whether the values are names of things rather than amounts.
    #[must_use]
    pub fn is_choice(&self) -> bool {
        let is_word =
            |label: &&str| !label.starts_with(|c: char| "+-.".contains(c) || c.is_ascii_digit());
        self.count() == 2
            || (!self.labels.is_empty() && self.labels.iter().filter(|l| is_word(l)).count() > 2)
    }

    /// Whether the values go to both sides of 0.
    #[must_use]
    pub fn is_signed(&self) -> bool {
        self.labels.is_empty() && self.centre > self.min as i16
    }

    /// The place of 0 in a range that goes to both sides of it, otherwise the first place.
    #[must_use]
    pub fn zero(&self) -> usize {
        if self.is_signed() {
            self.index(self.centre.unsigned_abs())
        } else {
            0
        }
    }

    /// How the FS1R writes the value at a place.
    #[must_use]
    pub fn text(&self, index: usize) -> Cow<'static, str> {
        if let Some(&label) = self.labels.get(index) {
            return label.into();
        }
        let shown = i32::from(self.value(index)) - i32::from(self.centre);
        match self.scale {
            1 if self.is_signed() && shown != 0 => format!("{shown:+}").into(),
            1 => shown.to_string().into(),
            scale => format!("{:.1}", f64::from(shown) / f64::from(scale)).into(),
        }
    }
}

impl Param {
    #[must_use]
    pub fn by_id(id: &str) -> Option<&'static Self> {
        PARAMS.iter().find(|p| p.id == id)
    }

    /// The parameter under the current effect types. `None` if the current type doesn't use it.
    #[must_use]
    pub fn view(&self, state: &Fs1rState) -> Option<View> {
        self.view_under([0x58, 0x5B, 0x5F].map(|at| state.perf_fx(at)))
    }

    /// The same under these types of the reverb, the variation and the insertion effect.
    #[must_use]
    pub fn view_under(&self, [reverb, variation, insertion]: [u8; 3]) -> Option<View> {
        let plain = View {
            name: self.name,
            min: self.min,
            max: self.max,
            centre: self.centre,
            scale: self.scale,
            codes: self.codes,
            labels: self.labels,
        };
        if self.block != Block::Performance {
            return Some(plain);
        }
        let offset = usize::from(self.offset);
        let (types, kind, slot) = match offset {
            80..96 => (&REVERB_PARAMS[..], reverb, (offset - 80) / 2),
            96..104 => (&REVERB_PARAMS[..], reverb, offset - 96 + 8),
            104..136 => (&VARIATION_PARAMS[..], variation, (offset - 104) / 2),
            136..168 => (&INSERTION_PARAMS[..], insertion, (offset - 136) / 2),
            _ => return Some(plain),
        };
        let used = types.get(usize::from(kind))?[slot].as_ref()?;
        Some(View {
            name: used.name,
            min: used.min,
            max: used.max,
            centre: 0,
            scale: if used.labels.is_empty() { 10 } else { 1 },
            codes: &[],
            labels: used.labels,
        })
    }

    const fn mask(&self) -> u16 {
        ((1 << self.width) - 1) << self.shift
    }
}

impl Fs1rState {
    fn block(&self, block: Block, at: Target) -> &[u8] {
        let part = at.part.min(3);
        match block {
            Block::System => &self.sys,
            Block::Performance => &self.perf[..PART_OFFSET],
            Block::Part => &self.perf[PART_OFFSET + part * PART_LEN..][..PART_LEN],
            Block::Voice => &self.voices[part][..crate::patch::VOICE_COMMON_LEN],
            Block::Operator => {
                let start = crate::patch::VOICE_COMMON_LEN + at.op.min(7) * crate::patch::OP_LEN;
                &self.voices[part][start..][..crate::patch::OP_LEN]
            }
        }
    }

    fn block_mut(&mut self, block: Block, at: Target) -> &mut [u8] {
        let part = at.part.min(3);
        match block {
            Block::System => &mut self.sys,
            Block::Performance => &mut self.perf[..PART_OFFSET],
            Block::Part => &mut self.perf[PART_OFFSET + part * PART_LEN..][..PART_LEN],
            Block::Voice => &mut self.voices[part][..crate::patch::VOICE_COMMON_LEN],
            Block::Operator => {
                let start = crate::patch::VOICE_COMMON_LEN + at.op.min(7) * crate::patch::OP_LEN;
                &mut self.voices[part][start..][..crate::patch::OP_LEN]
            }
        }
    }

    /// The whole value that the parameter's bits are in.
    fn param_word(&self, param: &Param, at: Target) -> u16 {
        let bytes = &self.block(param.block, at)[usize::from(param.offset)..];
        if param.wide {
            u16::from(bytes[0] & 0x7F) << 7 | u16::from(bytes[1] & 0x7F)
        } else {
            u16::from(bytes[0])
        }
    }

    /// The stored value of a parameter.
    #[must_use]
    pub fn param(&self, param: &Param, at: Target) -> u16 {
        (self.param_word(param, at) & param.mask()) >> param.shift
    }

    /// Store a value, and give the message that makes the same change in the engine.
    pub fn set_param(&mut self, param: &Param, at: Target, value: u16) -> [u8; 10] {
        let mask = param.mask();
        let word = (self.param_word(param, at) & !mask) | ((value << param.shift) & mask);
        // The device number may be what changes, and the engine still has the old one.
        let (part, op) = (at.part.min(3) as u8, at.op.min(7) as u8);
        let (mid, low) = ((param.offset >> 7) as u8, (param.offset & 0x7F) as u8);
        let message = match param.block {
            Block::System => self.change(0x00, mid, low, word),
            Block::Performance => self.change(0x10, mid, low, word),
            Block::Part => self.change(0x30 + part, mid, low, word),
            Block::Voice => self.change(0x40 + part, mid, low, word),
            Block::Operator => self.change(0x60 + part, op, low, word),
        };
        let bytes = &mut self.block_mut(param.block, at)[usize::from(param.offset)..];
        if param.wide {
            bytes[0] = (word >> 7) as u8;
            bytes[1] = (word & 0x7F) as u8;
        } else {
            bytes[0] = word as u8;
        }
        message
    }
}
