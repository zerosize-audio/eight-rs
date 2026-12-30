// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! What moves the sound from outside while the engine renders, and what others listen to.
//!
//! The engine's side is our change to FSVR, `patches/fsvr-xmod.patch`.

use std::marker::PhantomData;
use std::mem::MaybeUninit;
use std::ptr::{null, null_mut};

use crate::ffi::{FsvrModulation, FsvrOffset};
use crate::fs1r_params::{Block, Param, View};

/// The most parameters that can move at once.
pub const MAX_MOVED: usize = 1024;

/// A signal that goes into the sound of one part, a value for each frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// Turns, into every voiced operator.
    Phase,
    /// Semitones.
    Pitch,
    /// Semitones, into the centre of every formant.
    Formant,
    /// Octaves.
    Cutoff,
    /// Added to the part's gain of 1, after the filter.
    Level,
    /// Of the whole width.
    Pan,
}

/// A signal that others listen to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// An operator (0-7), all voices added up.
    Voiced(usize),
    Unvoiced(usize),
    /// A part (0-3), before the effects.
    Part(usize),
    /// These follow the voice that plays the newest note.
    Lfo1,
    Lfo2,
    PitchEg,
    FilterEg,
    VoicedEg(usize),
    UnvoicedEg(usize),
    /// The place in the formant sequence, 0 to 1.
    Fseq,
}

/// Everything that goes in and out during one [`crate::FsvrDevice::render`].
///
/// With nothing in it, the engine makes the same bits as without it.
pub struct Modulation<'a> {
    raw: FsvrModulation,
    offsets: [MaybeUninit<FsvrOffset>; MAX_MOVED],
    frames: usize,
    signals: PhantomData<&'a mut [f32]>,
}

impl<'a> Modulation<'a> {
    #[must_use]
    #[expect(
        clippy::large_stack_arrays,
        reason = "32 KB, for the audio thread, which must not allocate"
    )]
    pub fn new(frames: usize) -> Self {
        let raw = FsvrModulation {
            phase: [null(); 4],
            pitch: [null(); 4],
            formant: [null(); 4],
            cutoff: [null(); 4],
            level: [null(); 4],
            pan: [null(); 4],
            offsets: null(),
            count: 0,
            voiced: [null_mut(); 8],
            unvoiced: [null_mut(); 8],
            part: [null_mut(); 4],
            lfo1: null_mut(),
            lfo2: null_mut(),
            pitch_eg: null_mut(),
            filter_eg: null_mut(),
            voiced_eg: [null_mut(); 8],
            unvoiced_eg: [null_mut(); 8],
            fseq: null_mut(),
        };
        Self {
            raw,
            offsets: [const { MaybeUninit::uninit() }; MAX_MOVED],
            frames,
            signals: PhantomData,
        }
    }

    #[must_use]
    pub fn frames(&self) -> usize {
        self.frames
    }

    /// Sends a signal into a part.
    ///
    /// # Panics
    /// If the signal is too short, or there is no such part.
    pub fn send(&mut self, input: Input, part: usize, signal: &'a [f32]) {
        assert!(signal.len() >= self.frames);
        let inputs = match input {
            Input::Phase => &mut self.raw.phase,
            Input::Pitch => &mut self.raw.pitch,
            Input::Formant => &mut self.raw.formant,
            Input::Cutoff => &mut self.raw.cutoff,
            Input::Level => &mut self.raw.level,
            Input::Pan => &mut self.raw.pan,
        };
        inputs[part] = signal.as_ptr();
    }

    /// Moves a parameter by a signal, where 1 is its whole range, and keeps it within what `view`
    /// allows. `part` is `None` for every part. The patch keeps its own value.
    ///
    /// Returns false if too many parameters move already, or if it isn't a part of the patch.
    ///
    /// # Panics
    /// If the signal is too short, or there is no such part or operator.
    pub fn shift(
        &mut self,
        param: &Param,
        view: &View,
        part: Option<usize>,
        op: usize,
        signal: &'a [f32],
    ) -> bool {
        assert!(signal.len() >= self.frames && part.unwrap_or(0) < 4 && op < 8);
        let (block, len) = match param.block {
            Block::System => return false,
            Block::Performance => (0, 192),
            Block::Part => (1, crate::patch::PART_LEN),
            Block::Voice => (2, crate::patch::VOICE_COMMON_LEN),
            Block::Operator => (3, crate::patch::OP_LEN),
        };
        assert!(usize::from(param.offset) + usize::from(param.wide) < len);
        let Some(offset) = self.offsets.get_mut(self.raw.count as usize) else {
            return false;
        };
        offset.write(FsvrOffset {
            value: signal.as_ptr(),
            scale: f32::from(view.max - view.min),
            at: param.offset,
            lo: view.min,
            hi: view.max,
            block,
            part: part.map_or(0xFF, |p| p as u8),
            op: op as u8,
            shift: param.shift,
            width: param.width,
            wide: param.wide.into(),
        });
        self.raw.count += 1;
        true
    }

    /// Lets others listen. The operators are added to what the buffer has, so it has to be 0.
    ///
    /// # Panics
    /// If the buffer is too short, or there is no such part or operator.
    pub fn listen(&mut self, output: Output, buffer: &'a mut [f32]) {
        assert!(buffer.len() >= self.frames);
        let raw = &mut self.raw;
        let place = match output {
            Output::Voiced(op) => &mut raw.voiced[op],
            Output::Unvoiced(op) => &mut raw.unvoiced[op],
            Output::Part(part) => &mut raw.part[part],
            Output::Lfo1 => &mut raw.lfo1,
            Output::Lfo2 => &mut raw.lfo2,
            Output::PitchEg => &mut raw.pitch_eg,
            Output::FilterEg => &mut raw.filter_eg,
            Output::VoicedEg(op) => &mut raw.voiced_eg[op],
            Output::UnvoicedEg(op) => &mut raw.unvoiced_eg[op],
            Output::Fseq => &mut raw.fseq,
        };
        *place = buffer.as_mut_ptr();
    }

    pub(crate) fn raw(&mut self) -> &FsvrModulation {
        // The first `count` of them have been written.
        self.raw.offsets = self.offsets.as_ptr().cast();
        &self.raw
    }
}
