// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The FS1R's main output: a Sanyo LC78834M converter and the analog low-pass filters behind it.
//!
//! The parts and their values are in Yamaha's service manual, the converter's figures in Sanyo's
//! datasheet (EN4838). `docs/DAC.md` says what is modelled and what isn't. In short, this is the
//! frequency response of the whole path: a slight loss of treble and the converter's ripple of
//! 0.05 dB. FSVR already cuts its output to the converter's 18 bits.
//!
//! The filter has the least delay that its response allows, so notes keep their timing.

use std::f64::consts::{PI, TAU};

use crate::ENGINE_SAMPLE_RATE;

/// Length of the filter in samples at 48 kHz. Other rates get the same length in time.
const TAPS: f64 = 96.0;
/// The sums run in this many lanes, which the compiler turns into vectors.
const LANES: usize = 8;
/// Points between 0 Hz and half the sample rate where the response is worked out.
const POINTS: usize = 2048;
/// Seconds for fading the converter in or out.
const FADE: f64 = 0.02;

/// Every second tap of the 43-tap half-band filter that first doubles the sample rate, from the
/// centre out; the others are 0, and 0.5 in the centre. The datasheet gives its order and its ripple
/// of 0.05 dB, but no taps: this is the equiripple filter with those figures. It drops off at 0.45 of
/// the sample rate and its stopband is 45 dB down, which is what the datasheet's plot shows.
const HALF_BAND: [f64; 11] = [
    0.317_372_08,
    -0.103_315_05,
    0.059_097_59,
    -0.039_252_29,
    0.027_651_13,
    -0.019_917_45,
    0.014_379_48,
    -0.010_260_58,
    0.007_146_87,
    -0.004_791_58,
    0.004_776_31,
];
/// Where the half-band filter's stopband lies.
const STOPBAND: f64 = 0.005_773;

/// Size of the response at `freq` in Hz, without the coupling capacitors. It is 1 at 0 Hz.
fn response(freq: f64) -> f64 {
    let turn = TAU * freq / (2.0 * ENGINE_SAMPLE_RATE);
    let ripple = |turn: f64| {
        let sides = (0..).step_by(2).zip(HALF_BAND);
        0.5 + 2.0
            * sides
                .map(|(k, tap)| tap * (turn * f64::from(k + 1)).cos())
                .sum::<f64>()
    };
    // The engine's output has nothing above 24 kHz, so the converter's images aren't modelled.
    let digital = if freq < ENGINE_SAMPLE_RATE {
        ripple(turn).abs().max(STOPBAND)
    } else {
        STOPBAND
    };

    // The converter holds each of its 192,000 values a second until the next.
    let x = PI * freq / (4.0 * ENGINE_SAMPLE_RATE);
    let hold = if x == 0.0 {
        1.0
    } else {
        (x.sin() / x).abs().max(STOPBAND)
    };

    // A third-order Sallen-Key low-pass: three resistors of 6.8 k with C195, C196 and C197.
    let speed = TAU * freq;
    let [c195, c196, c197] = [1_000e-12, 2_700e-12, 150e-12].map(|farads| speed * 6_800.0 * farads);
    let sallen_key =
        (1.0 - 2.0 * c197 * (c195 + c196)).hypot(3.0 * c197 + c195 - c195 * c196 * c197);

    // The buffer, the output amplifier and the socket each have a capacitor against the treble.
    let poles: f64 = [
        6_800.0 * 470e-12,
        33_000.0 * 100e-12,
        (470.0 + 470.0) * 2_200e-12,
    ]
    .map(|seconds| (speed * seconds).hypot(1.0))
    .iter()
    .product();

    digital * hold / (sallen_key * poles) / ripple(0.0)
}

/// The minimum-phase filter with this [`response`] at `rate`, by way of its cepstrum.
fn design(rate: f64) -> Vec<f32> {
    let len = ((TAPS * rate / ENGINE_SAMPLE_RATE) as usize).next_multiple_of(LANES);
    let logs: Vec<f64> = (0..=POINTS)
        .map(|i| {
            // The first and the last point belong to the spectrum once, the others twice.
            let share = if i == 0 || i == POINTS { 0.5 } else { 1.0 };
            share * response(i as f64 / POINTS as f64 * rate / 2.0).ln()
        })
        .collect();
    let cepstrum: Vec<f64> = (0..len)
        .map(|n| {
            let sum: f64 = logs
                .iter()
                .enumerate()
                .map(|(i, log)| log * (PI * (i * n % (2 * POINTS)) as f64 / POINTS as f64).cos())
                .sum();
            sum / POINTS as f64 * if n == 0 { 1.0 } else { 2.0 }
        })
        .collect();
    let mut taps = vec![cepstrum[0].exp()];
    for n in 1..len {
        let sum: f64 = (1..=n).map(|k| k as f64 * cepstrum[k] * taps[n - k]).sum();
        taps.push(sum / n as f64);
    }
    // Oldest sample first, as the history has them.
    taps.iter().rev().map(|&tap| tap as f32).collect()
}

/// One of the capacitors in series with the output, which keep out what doesn't move.
#[derive(Clone, Copy)]
struct Coupling {
    leak: f32,
    charge: [f32; 2],
}

impl Coupling {
    fn new(seconds: f64, rate: f64) -> Self {
        Self {
            leak: (1.0 - (-1.0 / (seconds * rate)).exp()) as f32,
            charge: [0.0; 2],
        }
    }

    fn pass(&mut self, channel: usize, x: f32) -> f32 {
        let out = x - self.charge[channel];
        self.charge[channel] += self.leak * out;
        out
    }
}

/// The output stage. It starts off, and what goes through it then stays as it is.
pub struct Dac {
    on: bool,
    /// Share of the converter, 0 to 1.
    mix: f32,
    step: f32,
    taps: Vec<f32>,
    /// The last samples, twice, so that any stretch is in one piece.
    history: [Vec<f32>; 2],
    at: usize,
    coupling: [Coupling; 2],
}

impl Dac {
    /// Allocates and takes a moment: not for the audio thread.
    #[must_use]
    pub fn new(rate: f64) -> Self {
        let taps = design(rate);
        let history = vec![0.0; 2 * taps.len()];
        Self {
            on: false,
            mix: 0.0,
            step: (1.0 / (FADE * rate)) as f32,
            taps,
            history: [history.clone(), history],
            at: 0,
            // C194 with R180, and the 22 uF of the output with its 10 k.
            coupling: [47_000.0 * 3.3e-6, 10_000.0 * 22e-6].map(|s| Coupling::new(s, rate)),
        }
    }

    #[must_use]
    pub const fn is_on(&self) -> bool {
        self.on
    }

    /// Switches with a short fade.
    pub const fn set_on(&mut self, on: bool) {
        self.on = on;
    }

    /// Switches at once, for when nothing is playing yet.
    pub fn start(&mut self, on: bool) {
        self.on = on;
        self.mix = f32::from(u8::from(on));
        self.clear();
    }

    fn clear(&mut self) {
        for history in &mut self.history {
            history.fill(0.0);
        }
        for coupling in &mut self.coupling {
            coupling.charge = [0.0; 2];
        }
    }

    /// Sends a block through the output stage.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if !self.on && self.mix == 0.0 {
            return;
        }
        let len = self.taps.len();
        for (l, r) in left.iter_mut().zip(right) {
            self.mix = if self.on {
                (self.mix + self.step).min(1.0)
            } else {
                (self.mix - self.step).max(0.0)
            };
            for (channel, x) in [l, r].into_iter().enumerate() {
                let history = &mut self.history[channel];
                history[self.at] = *x;
                history[self.at + len] = *x;
                let recent = &history[self.at + 1..=self.at + len];
                let mut sums = [0.0_f32; LANES];
                let lanes = recent.as_chunks::<LANES>().0.iter();
                for (xs, taps) in lanes.zip(self.taps.as_chunks::<LANES>().0) {
                    for ((sum, x), tap) in sums.iter_mut().zip(xs).zip(taps) {
                        *sum += x * tap;
                    }
                }
                let mut y = sums.iter().sum();
                for coupling in &mut self.coupling {
                    y = coupling.pass(channel, y);
                }
                *x += (y - *x) * self.mix;
            }
            self.at = (self.at + 1) % len;
        }
        if !self.on && self.mix == 0.0 {
            // The next time starts from silence, under the fade.
            self.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATES: [f64; 5] = [44_100.0, 48_000.0, 88_200.0, 96_000.0, 192_000.0];

    fn tone(freq: f64, rate: f64, len: usize) -> Vec<f32> {
        (0..len)
            .map(|i| (0.5 * (TAU * freq * i as f64 / rate).sin()) as f32)
            .collect()
    }

    /// What the output stage does to the level of a tone, in dB.
    fn level(dac: &mut Dac, freq: f64, rate: f64) -> f64 {
        dac.start(true);
        let settle = (rate / 2.0) as usize;
        let mut left = tone(freq, rate, settle + rate as usize);
        let mut right = left.clone();
        dac.process(&mut left, &mut right);
        assert_eq!(left, right);
        let (re, im) = left[settle..]
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(re, im), (i, x)| {
                let (sin, cos) = (TAU * freq * i as f64 / rate).sin_cos();
                (re + f64::from(*x) * cos, im + f64::from(*x) * sin)
            });
        20.0 * (4.0 * f64::hypot(re, im) / rate).log10()
    }

    #[test]
    fn treble_falls_as_the_schematic_says_at_every_rate() {
        // Worked out apart from this code: the analog stages with the 192 kHz hold, against 1 kHz.
        const SCHEMATIC: [(f64, f64); 7] = [
            (5_000.0, -0.09),
            (8_000.0, -0.24),
            (10_000.0, -0.38),
            (12_000.0, -0.56),
            (15_000.0, -0.90),
            (18_000.0, -1.38),
            (20_000.0, -1.81),
        ];
        for rate in RATES {
            let mut dac = Dac::new(rate);
            let reference = level(&mut dac, 1_000.0, rate);
            assert!(reference.abs() < 0.06, "{rate}: {reference} dB at 1 kHz");
            for (freq, expected) in SCHEMATIC {
                let got = level(&mut dac, freq, rate) - reference;
                // The converter's ripple comes on top, at 1 kHz as well.
                assert!(
                    (got - expected).abs() < 0.11,
                    "{rate}: {got:.3} dB at {freq} Hz, not {expected}"
                );
            }
        }
    }

    #[test]
    fn the_filter_has_the_response_it_was_designed_for() {
        for rate in RATES {
            let mut dac = Dac::new(rate);
            for freq in (1..=20).map(|k| f64::from(k) * 1_000.0) {
                let wanted = 20.0 * response(freq).log10();
                let got = level(&mut dac, freq, rate);
                assert!(
                    (got - wanted).abs() < 0.01,
                    "{rate}: {got:.3} dB at {freq} Hz, not {wanted:.3}"
                );
            }
        }
    }

    #[test]
    fn bass_stays_and_a_constant_offset_goes() {
        let rate = 48_000.0;
        let mut dac = Dac::new(rate);
        assert!(level(&mut dac, 20.0, rate).abs() < 0.03);
        dac.start(true);
        let (mut l, mut r) = (vec![0.5; 96_000], vec![-0.5; 96_000]);
        dac.process(&mut l, &mut r);
        assert!(l[95_999].abs() < 1e-3 && r[95_999].abs() < 1e-3);
    }

    #[test]
    fn off_changes_nothing_and_blocks_of_any_size_sound_the_same() {
        let input = tone(997.0, 48_000.0, 4_800);
        let mut dac = Dac::new(48_000.0);
        let (mut l, mut r) = (input.clone(), input.clone());
        dac.process(&mut l, &mut r);
        assert_eq!((&l, &r), (&input, &input));

        dac.start(true);
        dac.process(&mut l, &mut r);
        dac.start(true);
        let (mut l2, mut r2) = (input.clone(), input);
        for (l, r) in l2.chunks_mut(37).zip(r2.chunks_mut(37)) {
            dac.process(l, r);
        }
        assert_eq!((l, r), (l2, r2));
    }

    #[test]
    fn switching_makes_no_click_and_ends_at_the_plain_sound() {
        let input = tone(200.0, 48_000.0, 48_000);
        let (mut l, mut r) = (input.clone(), input.clone());
        let mut dac = Dac::new(48_000.0);
        for (block, (l, r)) in l.chunks_mut(480).zip(r.chunks_mut(480)).enumerate() {
            dac.set_on((20..60).contains(&block));
            dac.process(l, r);
        }
        let jump = |x: &[f32]| {
            x.windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max)
        };
        assert!(jump(&l) < 1.05 * jump(&input), "{}", jump(&l));
        assert_eq!(l[..20 * 480], input[..20 * 480]);
        assert_ne!(l[40 * 480..60 * 480], input[40 * 480..60 * 480]);
        assert_eq!(l[63 * 480..], input[63 * 480..]);
        assert_eq!(l, r);
    }

    #[test]
    fn notes_keep_their_timing() {
        for rate in RATES {
            let mut dac = Dac::new(rate);
            dac.start(true);
            let (mut l, mut r) = (vec![0.0; 512], vec![0.0; 512]);
            (l[0], r[0]) = (1.0, 1.0);
            dac.process(&mut l, &mut r);
            let peak = (0..512)
                .max_by(|&a, &b| l[a].abs().total_cmp(&l[b].abs()))
                .unwrap();
            assert!(peak as f64 / rate < 50e-6, "{rate}: {peak} samples late");
        }
    }
}
