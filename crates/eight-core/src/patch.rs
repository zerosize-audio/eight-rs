// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Structured representation of the Yamaha FS1R device state (System + Performance + 4 Voices + Fseq)
//! backed directly by the exact FS1R bulk-dump byte layouts used by `fsvr::Device`.

use crate::sysex::{bulk_dump, param_change};

pub const SYS_LEN: usize = 76;
/// The device number: 0-15, or 16 for all.
const SYS_DEVICE: usize = 0x49;
pub const PERF_LEN: usize = 400;
pub const PERF_COMMON_LEN: usize = 80;
pub const PERF_FX_OFFSET: usize = 80;
pub const PERF_FX_LEN: usize = 112;
pub const PART_OFFSET: usize = 192;
pub const PART_LEN: usize = 52;
pub const VOICE_LEN: usize = 608;
pub const VOICE_COMMON_LEN: usize = 112;
pub const OP_LEN: usize = 62;
pub const OP_UNV_OFFSET: usize = 35;

/// Complete editable snapshot of an FS1R Performance + 4 Parts + 4 Voices (+ optional Fseq).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fs1rState {
    pub sys: [u8; SYS_LEN],
    pub perf: [u8; PERF_LEN],
    pub voices: [[u8; VOICE_LEN]; 4],
    pub fseq_raw: Option<Vec<u8>>,
}

impl Default for Fs1rState {
    fn default() -> Self {
        Self::init_template(0)
    }
}

impl Fs1rState {
    /// Parse a stream of FS1R bulk-dump `SysEx` messages (as returned by `FsvrDevice::get_state()`).
    #[must_use]
    pub fn from_sysex_stream(data: &[u8]) -> Option<Self> {
        let mut state = Self::blank();
        let mut got_any = false;
        let mut i = 0usize;
        while i < data.len() {
            if data[i] != 0xF0 {
                i += 1;
                continue;
            }
            let Some(rel_end) = data[i + 1..].iter().position(|&b| b == 0xF7) else {
                break;
            };
            let msg = &data[i..=i + 1 + rel_end];
            i += rel_end + 2;
            // F0 43 0n 5E len_hi len_lo ah am al payload... csum F7
            if msg.len() < 12 || msg[1] != 0x43 || (msg[2] & 0xF0) != 0x00 || msg[3] != 0x5E {
                continue;
            }
            let ah = msg[6];
            let payload = &msg[9..msg.len() - 2];
            match ah {
                0x00 if payload.len() >= SYS_LEN => {
                    state.sys.copy_from_slice(&payload[..SYS_LEN]);
                    // Builds before 0.1.0 wrote these three by mistake, into every project and
                    // export. They play 40 semitones and 64 cents low.
                    if (state.sys[0x00], state.sys[0x01], state.sys[0x06]) == (0, 64, 24) {
                        state.sys[0x00] = 64;
                        state.sys[0x01] = 0;
                        state.sys[0x06] = 64;
                    }
                    got_any = true;
                }
                0x10 | 0x11 if payload.len() >= PERF_LEN => {
                    state.perf.copy_from_slice(&payload[..PERF_LEN]);
                    got_any = true;
                }
                0x40..=0x43 if payload.len() >= VOICE_LEN => {
                    let p = (ah - 0x40) as usize;
                    state.voices[p].copy_from_slice(&payload[..VOICE_LEN]);
                    got_any = true;
                }
                0x60 | 0x61 if !payload.is_empty() => {
                    state.fseq_raw = Some(payload.to_vec());
                    got_any = true;
                }
                _ => {}
            }
        }
        got_any.then_some(state)
    }

    /// Serialize into a contiguous FS1R bulk-dump stream accepted by `FsvrDevice::set_state()`.
    #[must_use]
    pub fn to_sysex_stream(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(3200);
        out.extend_from_slice(&bulk_dump(0x00, 0x00, 0x00, &self.sys));
        out.extend_from_slice(&bulk_dump(0x10, 0x00, 0x00, &self.perf));
        for (p, v) in self.voices.iter().enumerate() {
            out.extend_from_slice(&bulk_dump(0x40 + p as u8, 0x00, 0x00, v));
        }
        if let Some(fseq) = &self.fseq_raw {
            out.extend_from_slice(&bulk_dump(0x60, 0x00, 0x00, fseq));
        }
        out
    }

    /// A parameter change addressed to the device number in the system settings. The engine leaves
    /// out messages for another device, as an FS1R does.
    pub(crate) fn change(&self, high: u8, mid: u8, low: u8, value: u16) -> [u8; 10] {
        let mut message = param_change(high, mid, low, value);
        if self.sys[SYS_DEVICE] < 0x10 {
            message[2] |= self.sys[SYS_DEVICE];
        }
        message
    }

    /// Blank valid FS1R state with safe neutral defaults.
    #[must_use]
    pub fn blank() -> Self {
        let mut sys = [0u8; SYS_LEN];
        sys[0x00] = 64; // master tune 0
        sys[0x06] = 64; // master note shift 0 (the performance, part and voice shifts have 24 as 0)
        sys[0x08] = 0; // performance mode
        sys[0x09] = 0x10; // perf channel = omni
        sys[0x12] = 1; // bank select on
        sys[0x13] = 1; // pgm change on
        sys[0x14] = 1; // knob rcv on
        sys[0x16] = 16; // KN1 CC16
        sys[0x17] = 17; // KN2 CC17
        sys[0x18] = 18; // KN3 CC18
        sys[0x19] = 19; // KN4 CC19
        sys[0x1A] = 20;
        sys[0x1B] = 21;
        sys[0x1C] = 22;
        sys[0x1D] = 23;
        sys[0x1E] = 4; // FC
        sys[0x1F] = 2; // BC
        sys[0x20] = 14; // Formant CC
        sys[0x21] = 15; // FM CC

        let mut perf = [0u8; PERF_LEN];
        perf[..12].copy_from_slice(b"Init Perf   ");
        perf[0x10] = 127; // perf volume
        perf[0x11] = 64; // perf pan center
        perf[0x12] = 24; // perf note shift 0
        perf[0x18] = 7; // Fseq speed ratio hi (1000 = 100%)
        perf[0x19] = 104; // Fseq speed ratio lo
        perf[0x21] = 2; // Fseq play mode
        perf[0x27] = 64; // Fseq level vel
        perf[0x48..0x50].fill(64); // controller depth 0

        // Knobs 1-4 (HOME's E1-E4) move EG attack, EG release, reverb send and pan, on every part
        for (set, dest) in [24, 26, 19, 18].into_iter().enumerate() {
            perf[0x28 + set] = 0x0F; // parts 1-4
            perf[0x31 + 2 * set] = 1 << set; // source: this knob
            perf[0x40 + set] = dest;
            perf[0x48 + set] = 127; // full depth
        }

        // Neutral FX defaults (Reverb Hall 1 low return, Variation off, Insertion thru, flat EQ)
        let fx = &mut perf[PERF_FX_OFFSET..PERF_FX_OFFSET + PERF_FX_LEN];
        fx[0x58] = 1; // Reverb Type = Hall 1 (10 01 28 -> offset 48+0x28 = 88 = 0x58)
        fx[0x59] = 64; // Reverb Pan
        fx[0x5A] = 28; // Reverb Return
        fx[0x5B] = 0; // Variation Type = Off
        fx[0x5C] = 64; // Variation Pan
        fx[0x5D] = 0; // Variation Return
        fx[0x5F] = 0; // Insertion Type = Thru
        fx[0x60] = 64; // Insertion Pan
        fx[0x63] = 127; // Insertion Level
        fx[0x64] = 64; // EQ Low Gain = 0 dB
        fx[0x65] = 10; // EQ Low Freq
        fx[0x66] = 10; // EQ Low Q
        fx[0x68] = 64; // EQ Mid Gain = 0 dB
        fx[0x69] = 28; // EQ Mid Freq
        fx[0x6A] = 14; // EQ Mid Q
        fx[0x6B] = 64; // EQ High Gain = 0 dB
        fx[0x6C] = 44; // EQ High Freq
        fx[0x6D] = 10; // EQ High Q

        // 4 Parts: Part 1 active on Omni/Perf channel; Parts 2..4 off until enabled
        for p in 0..4 {
            let pt = &mut perf[PART_OFFSET + p * PART_LEN..PART_OFFSET + (p + 1) * PART_LEN];
            pt[0x00] = if p == 0 { 16 } else { 0 }; // note reserve
            pt[0x01] = u8::from(p == 0); // bank Int (active) vs off
            pt[0x03] = 0x7F; // rcv max off
            pt[0x04] = if p == 0 { 0x10 } else { 0x7F }; // pfm channel vs off
            pt[0x05] = 1; // POLY
            pt[0x07] = 1; // Filter ON
            pt[0x08] = 24; // Note Shift 0
            pt[0x09] = 64; // Detune 0
            pt[0x0A] = 64; // Voiced/Unvoiced balance center
            pt[0x0B] = 127; // Volume
            pt[0x0C] = 64; // Vel sense depth
            pt[0x0D] = 64; // Vel sense offset
            pt[0x0E] = 64; // Pan center
            pt[0x0F] = 0; // Note limit low
            pt[0x10] = 127; // Note limit high
            pt[0x11] = 127; // Dry level
            pt[0x12] = 0; // Variation send
            pt[0x13] = 36; // Reverb send
            pt[0x15..=0x23].fill(64);
            pt[0x26] = 66; // PB high +2
            pt[0x27] = 62; // PB low -2
            pt[0x28] = 50; // Pan scaling 0 (center)
            pt[0x2A] = 1; // vel lim low
            pt[0x2B] = 127; // vel lim high
            pt[0x2D] = 1; // sustain rcv on
            pt[0x2E] = 64;
            pt[0x2F] = 64;
        }

        let mut voices = [[0u8; VOICE_LEN]; 4];
        for v in &mut voices {
            Self::init_blank_voice(v);
        }

        Self {
            sys,
            perf,
            voices,
            fseq_raw: None,
        }
    }

    pub fn init_blank_voice(b: &mut [u8; VOICE_LEN]) {
        b.fill(0);
        b[..10].copy_from_slice(b"Init      ");
        b[0x1E] = 24;
        b[0x1F] = 50;
        b[0x20] = 50;
        b[0x21] = 50;
        b[0x22] = 50;
        b[0x3E] = 50;
        b[0x2C] = 0;
        b[0x3D] = 0;
        b[0x54] = 0; // LPF 24
        b[0x55] = 16; // Reso 0
        b[0x56] = 7;
        b[0x57] = 127; // Cutoff open
        b[0x58] = 7;
        b[0x5B] = 64;
        b[0x5C] = 64;
        b[0x5D] = 12; // Input gain 0 dB
        b[0x64] = 64; // FEG depth 0
        b[0x65] = 50;
        b[0x66] = 50;
        b[0x67] = 50;
        b[0x68] = 50;
        for o in 0..8usize {
            let p = &mut b[VOICE_COMMON_LEN + o * OP_LEN..VOICE_COMMON_LEN + (o + 1) * OP_LEN];
            p[0] = 24;
            p[1] = 1;
            p[4] = 7 << 3;
            p[5] = o as u8;
            p[7] = 15; // detune 0
            p[8] = 50;
            p[9] = 50;
            p[12] = 99;
            p[13] = 99;
            p[14] = 99;
            p[15] = 0;
            p[16] = 0;
            p[17] = 50;
            p[18] = 50;
            p[19] = 40;
            p[22] = 0;
            p[23] = 39;
            p[31] = 7 << 3;
            p[32] = 7;
            p[33] = 7;
            p[34] = 7;
            let q = &mut p[OP_UNV_OFFSET..];
            q[0] = 24;
            q[7] = 50;
            q[8] = 50;
            q[12] = 7;
            q[23] = 7;
            q[24] = 7;
            q[25] = 7;
            q[26] = 7;
        }
    }

    /// Clean algorithmic Init patch templates (0..8) constructed mathematically with zero Yamaha ROM dumps.
    pub const INIT_TEMPLATE_COUNT: usize = 8;

    #[must_use]
    pub fn init_template_name(idx: usize) -> &'static str {
        match idx % Self::INIT_TEMPLATE_COUNT {
            0 => "Init 8-Op EP",
            1 => "Formant Pad",
            2 => "Glass Bell",
            3 => "Warm Brass",
            4 => "Deep FM Bass",
            5 => "Silk Choir",
            6 => "Crystal Plk",
            _ => "Breath Organ",
        }
    }

    #[must_use]
    pub fn init_template(idx: usize) -> Self {
        let mut s = Self::blank();
        let name = Self::init_template_name(idx);
        s.set_perf_name(name);
        s.set_voice_name(0, name);
        let v = &mut s.voices[0];
        let set_op = |v: &mut [u8; VOICE_LEN],
                      op: usize,
                      coarse: u8,
                      fine: u8,
                      detune: u8,
                      form: u8,
                      level: u8,
                      l: [u8; 4],
                      t: [u8; 4]| {
            let p = &mut v[VOICE_COMMON_LEN + op * OP_LEN..VOICE_COMMON_LEN + (op + 1) * OP_LEN];
            p[1] = coarse;
            p[2] = fine;
            p[7] = detune;
            p[4] = (p[4] & !0x07) | (form & 0x07);
            p[22] = level;
            p[12..16].copy_from_slice(&l);
            p[16..20].copy_from_slice(&t);
            p[33] = (p[33] & 0x70) | 0x0A; // gentle velocity response
        };

        match idx % Self::INIT_TEMPLATE_COUNT {
            // 0: 8-Op FM Electric Piano (Alg 13 = index 12)
            0 => {
                v[0x0E] = 1; // Piano
                v[0x2C] = 12;
                v[0x3D] = 5;
                v[0x57] = 114;
                set_op(v, 2, 14, 0, 16, 0, 68, [99, 10, 0, 0], [0, 32, 48, 35]);
                set_op(v, 3, 1, 0, 15, 0, 99, [99, 86, 52, 0], [0, 52, 74, 42]);
                set_op(v, 4, 1, 0, 17, 0, 76, [99, 64, 30, 0], [0, 48, 66, 40]);
                set_op(v, 5, 1, 0, 14, 0, 95, [99, 88, 56, 0], [0, 54, 76, 44]);
                s.set_perf_fx(0x58, 1); // Hall 1
                s.set_perf_fx(0x5A, 34);
                s.set_perf_fx(0x5B, 1); // Chorus
                s.set_perf_fx(0x5D, 36);
                s.set_part(0, 0x12, 32);
                s.set_part(0, 0x13, 42);
            }
            // 1: Formant Pad (spectral form = FORMANT/RES + slow filter sweep)
            1 => {
                v[0x0E] = 12; // Syn Pad
                v[0x2C] = 5;
                v[0x3D] = 3;
                v[0x54] = 0; // LPF24
                v[0x55] = 44; // resonance
                v[0x57] = 76; // warm cutoff
                v[0x64] = 86; // positive FEG depth
                v[0x65] = 45;
                v[0x66] = 92;
                v[0x67] = 74;
                v[0x68] = 65;
                v[0x69] = 62;
                v[0x6A] = 68;
                v[0x6B] = 72;
                v[0x6C] = 64;
                v[0x10] = 4; // LFO1 sine
                v[0x11] = 28;
                v[0x17] = 22;
                set_op(v, 0, 2, 0, 13, 7, 78, [99, 92, 88, 0], [18, 52, 62, 58]);
                set_op(v, 1, 1, 0, 17, 5, 95, [99, 95, 90, 0], [16, 50, 62, 60]);
                set_op(v, 2, 3, 2, 12, 7, 68, [99, 90, 82, 0], [20, 54, 64, 60]);
                set_op(v, 3, 1, 0, 18, 1, 92, [99, 94, 88, 0], [18, 52, 64, 60]);
                s.set_perf_fx(0x58, 2); // Hall 2
                s.set_perf_fx(0x5A, 56);
                s.set_perf_fx(0x5B, 4); // Symphonic
                s.set_perf_fx(0x5D, 54);
                s.set_part(0, 0x12, 48);
                s.set_part(0, 0x13, 56);
            }
            // 2: Glass Bell (high inharmonic ratios + shimmer)
            2 => {
                v[0x0E] = 2; // Chromatic
                v[0x2C] = 6;
                v[0x3D] = 4;
                v[0x57] = 124;
                set_op(v, 0, 7, 14, 15, 0, 74, [99, 45, 0, 0], [0, 44, 66, 64]);
                set_op(v, 1, 1, 0, 15, 0, 96, [99, 78, 0, 0], [0, 58, 78, 70]);
                set_op(v, 2, 3, 0, 18, 3, 86, [99, 62, 0, 0], [0, 52, 74, 68]);
                set_op(v, 3, 5, 6, 12, 0, 78, [99, 54, 0, 0], [0, 46, 68, 66]);
                s.set_perf_fx(0x58, 8); // Plate
                s.set_perf_fx(0x5A, 52);
                s.set_perf_fx(0x5B, 20); // Delay LCR
                s.set_perf_fx(0x5D, 42);
                s.set_part(0, 0x12, 40);
                s.set_part(0, 0x13, 54);
            }
            // 3: Warm Brass (All-1 saw-like spectral form + filter punch)
            3 => {
                v[0x0E] = 8; // Brass
                v[0x2C] = 12;
                v[0x3D] = 6;
                v[0x54] = 0;
                v[0x55] = 36;
                v[0x57] = 68;
                v[0x64] = 96;
                v[0x65] = 46;
                v[0x66] = 98;
                v[0x67] = 74;
                v[0x68] = 68;
                v[0x69] = 22;
                v[0x6A] = 48;
                v[0x6B] = 56;
                v[0x6C] = 38;
                set_op(v, 2, 1, 0, 12, 1, 82, [99, 92, 86, 0], [18, 42, 54, 34]);
                set_op(v, 3, 1, 0, 18, 1, 96, [99, 95, 92, 0], [16, 44, 56, 36]);
                set_op(v, 4, 2, 0, 14, 2, 70, [99, 86, 78, 0], [20, 46, 56, 36]);
                set_op(v, 5, 1, 0, 15, 0, 94, [99, 94, 90, 0], [14, 42, 54, 34]);
                s.set_perf_fx(0x58, 6); // Stage 1
                s.set_perf_fx(0x5A, 38);
                s.set_part(0, 0x13, 38);
            }
            // 4: Deep FM Bass (tight 2-stack punchy bass)
            4 => {
                v[0x0E] = 5; // Bass
                v[0x1E] = 12; // -12 semitones
                v[0x2C] = 1;
                v[0x3D] = 6;
                v[0x54] = 0;
                v[0x55] = 34;
                v[0x57] = 88;
                set_op(v, 0, 2, 0, 15, 0, 74, [99, 30, 0, 0], [0, 28, 40, 22]);
                set_op(v, 1, 1, 0, 15, 0, 82, [99, 55, 25, 0], [0, 34, 46, 24]);
                set_op(v, 2, 1, 0, 16, 0, 86, [99, 72, 48, 0], [0, 38, 50, 24]);
                set_op(v, 3, 1, 0, 15, 0, 99, [99, 92, 86, 0], [0, 40, 52, 26]);
                s.set_part(0, 0x05, 0); // MONO
                s.set_perf_fx(0x58, 3); // Room 1
                s.set_perf_fx(0x5A, 18);
                s.set_part(0, 0x13, 18);
            }
            // 5: Silk Choir (Formant operators + unvoiced breath)
            5 => {
                v[0x0E] = 19; // Vocal
                v[0x2C] = 0; // All 8 parallel carriers!
                v[0x3D] = 2;
                v[0x57] = 96;
                // The formants of an "ah". A formant operator's frequency is absolute, not a ratio:
                // coarse 17 is about 880 Hz, a coarse step is an octave, and fine has 128 steps.
                set_op(v, 0, 16, 85, 14, 7, 97, [99, 94, 90, 0], [16, 52, 60, 56]); // 700 Hz
                set_op(v, 1, 17, 41, 16, 7, 93, [99, 92, 86, 0], [18, 54, 62, 58]); // 1.1 kHz
                set_op(v, 2, 18, 79, 13, 7, 84, [99, 90, 84, 0], [20, 56, 64, 60]); // 2.7 kHz
                set_op(v, 3, 18, 127, 17, 7, 76, [99, 88, 80, 0], [22, 58, 66, 62]); // 3.5 kHz
                for (o, bandwidth) in [44, 46, 52, 54].into_iter().enumerate() {
                    v[VOICE_COMMON_LEN + o * OP_LEN + 6] = bandwidth;
                }
                // A soft fundamental for body
                set_op(v, 4, 1, 0, 15, 0, 86, [99, 94, 90, 0], [16, 52, 60, 56]);
                // Add subtle unvoiced breath on UNV 1 & 2
                for o in 0..2usize {
                    let q = &mut v[VOICE_COMMON_LEN + o * OP_LEN + OP_UNV_OFFSET
                        ..VOICE_COMMON_LEN + (o + 1) * OP_LEN];
                    q[1] = (2 << 5) | (6 + o as u8 * 4);
                    q[4] = 36;
                    q[6] = (4 << 3) | 3;
                    q[11] = 68;
                    q[13] = 99;
                    q[14] = 92;
                    q[15] = 86;
                    q[16] = 0;
                    q[17] = 44;
                    q[18] = 56;
                    q[19] = 60;
                    q[20] = 56;
                }
                s.set_perf_fx(0x58, 2); // Hall 2
                s.set_perf_fx(0x5A, 62);
                s.set_perf_fx(0x5B, 2); // Celeste
                s.set_perf_fx(0x5D, 44);
                s.set_part(0, 0x12, 42);
                s.set_part(0, 0x13, 60);
            }
            // 6: Crystal Pluck (snappy resonant odd harmonics)
            6 => {
                v[0x0E] = 4; // Guitar
                v[0x2C] = 12;
                v[0x3D] = 5;
                v[0x57] = 118;
                set_op(v, 2, 4, 0, 15, 3, 84, [99, 0, 0, 0], [0, 26, 36, 30]);
                set_op(v, 3, 1, 0, 15, 0, 99, [99, 32, 0, 0], [0, 42, 54, 44]);
                set_op(v, 4, 2, 0, 17, 4, 78, [99, 10, 0, 0], [0, 30, 42, 34]);
                set_op(v, 5, 1, 0, 13, 0, 94, [99, 28, 0, 0], [0, 40, 52, 42]);
                s.set_perf_fx(0x58, 8);
                s.set_perf_fx(0x5A, 38);
                s.set_perf_fx(0x5B, 21); // Delay L,R
                s.set_perf_fx(0x5D, 46);
                s.set_part(0, 0x12, 44);
                s.set_part(0, 0x13, 36);
            }
            // 7: Breath Organ (parallel drawbar harmonics + Rotary Speaker)
            _ => {
                v[0x0E] = 3; // Organ
                v[0x2C] = 0; // 8 parallel carriers
                v[0x3D] = 3;
                v[0x57] = 112;
                let ratios = [1, 2, 3, 4, 6, 8, 10, 12];
                let levels = [96, 88, 82, 76, 68, 62, 50, 44];
                for o in 0..8 {
                    set_op(
                        v,
                        o,
                        ratios[o],
                        0,
                        15 + (o as u8 % 3).saturating_sub(1),
                        0,
                        levels[o],
                        [99, 99, 99, 0],
                        [0, 10, 10, 12],
                    );
                }
                s.set_perf_fx(0x58, 4); // Room 2
                s.set_perf_fx(0x5A, 32);
                s.set_perf_fx(0x5B, 8); // Rotary SP
                s.set_perf_fx(0x5D, 64);
                s.set_part(0, 0x12, 64);
                s.set_part(0, 0x13, 30);
            }
        }
        s.set_default_effects();
        s
    }

    /// Give the effects that the Init patches use the parameters that the synth sets with their type.
    fn set_default_effects(&mut self) {
        let reverb: [u8; 24] = match self.perf_fx(0x58) {
            1 => [
                0, 17, 0, 10, 0, 9, 0, 24, 0, 49, 0, 0, 0, 0, 0, 0, 0, 0, 34, 4, 69, 10, 64, 0,
            ],
            2 => [
                0, 27, 0, 10, 0, 28, 0, 6, 0, 46, 0, 0, 0, 0, 0, 0, 0, 0, 28, 3, 100, 10, 64, 0,
            ],
            3 => [
                0, 11, 0, 8, 0, 12, 0, 25, 0, 53, 0, 0, 0, 0, 0, 0, 0, 0, 15, 4, 74, 10, 64, 0,
            ],
            4 => [
                0, 9, 0, 10, 0, 8, 0, 15, 0, 60, 0, 0, 0, 0, 0, 0, 0, 0, 11, 4, 46, 7, 64, 0,
            ],
            6 => [
                0, 12, 0, 10, 0, 16, 0, 7, 0, 51, 0, 0, 0, 0, 0, 0, 0, 0, 29, 3, 61, 5, 79, 0,
            ],
            8 => [
                0, 15, 0, 5, 0, 7, 0, 6, 0, 54, 0, 0, 0, 0, 0, 0, 0, 0, 2, 3, 64, 7, 84, 0,
            ],
            _ => [0; 24],
        };
        let mut variation = [0_u8; 32];
        let set: &[(usize, u8)] = match self.perf_fx(0x5B) {
            1 => &[
                (1, 5),
                (3, 46),
                (5, 92),
                (7, 10),
                (11, 20),
                (13, 64),
                (15, 50),
                (17, 64),
                (29, 1),
            ],
            2 => &[
                (1, 15),
                (3, 25),
                (5, 94),
                (7, 102),
                (11, 28),
                (13, 64),
                (15, 46),
                (17, 64),
                (29, 1),
            ],
            4 => &[(1, 10), (3, 40), (11, 22), (13, 64), (15, 50), (17, 64)],
            8 => &[(1, 51), (3, 76), (11, 22), (13, 64), (15, 48), (17, 64)],
            20 => &[
                (0, 26),
                (1, 5),
                (2, 13),
                (3, 3),
                (4, 39),
                (5, 8),
                (6, 39),
                (7, 8),
                (9, 74),
                (11, 100),
                (13, 3),
                (25, 26),
                (27, 64),
                (29, 46),
                (31, 64),
            ],
            21 => &[
                (0, 19),
                (1, 68),
                (2, 29),
                (3, 38),
                (4, 29),
                (5, 40),
                (6, 29),
                (7, 38),
                (9, 87),
                (11, 3),
                (25, 26),
                (27, 64),
                (29, 46),
                (31, 64),
            ],
            _ => &[],
        };
        for &(at, value) in set {
            variation[at] = value;
        }
        self.perf[PERF_FX_OFFSET..][..24].copy_from_slice(&reverb);
        self.perf[PERF_FX_OFFSET + 24..][..32].copy_from_slice(&variation);
    }

    // ---- Fseq helpers ----
    /// The frames of the patch's own Fseq: pitch hi/lo, then eight bytes each of voiced frequency hi,
    /// lo and level, and of unvoiced frequency hi, lo and level.
    #[must_use]
    pub fn fseq_frames(&self) -> &[[u8; 50]] {
        let Some(raw) = self.fseq_raw.as_deref().filter(|r| r.len() > 32) else {
            return &[];
        };
        let frames = raw[32..].as_chunks::<50>().0;
        &frames[..frames.len().min(128 * (usize::from(raw[0x1B] & 3) + 1))]
    }

    /// The part that plays the Fseq, 0 to 3.
    #[must_use]
    pub fn fseq_part(&self) -> Option<u8> {
        (self.perf_c(0x15) & 7).checked_sub(1)
    }

    /// Voiced frequency of `track` in an Fseq frame, 0 to 16383 on a logarithmic scale.
    #[must_use]
    pub fn fseq_voiced_freq(frame: &[u8; 50], track: usize) -> u16 {
        let track = track.min(7);
        (u16::from(frame[2 + track]) << 7) | u16::from(frame[10 + track])
    }

    #[must_use]
    pub fn fseq_name(&self) -> String {
        self.fseq_raw
            .as_deref()
            .and_then(|r| r.get(..8))
            .map(clean_ascii)
            .unwrap_or_default()
    }

    // ---- Performance Common helpers ----
    #[must_use]
    pub fn perf_name(&self) -> String {
        String::from_utf8_lossy(&self.perf[..12])
            .trim_end()
            .to_owned()
    }

    pub fn set_perf_name(&mut self, name: &str) {
        let mut buf = [b' '; 12];
        for (dst, ch) in buf.iter_mut().zip(name.bytes()) {
            *dst = if (0x20..=0x7D).contains(&ch) {
                ch
            } else {
                b' '
            };
        }
        self.perf[..12].copy_from_slice(&buf);
    }

    #[must_use]
    pub fn perf_c(&self, idx: usize) -> u8 {
        self.perf.get(idx).copied().unwrap_or(0)
    }

    pub fn set_perf_c(&mut self, idx: usize, val: u8) -> [u8; 10] {
        let v = val & 0x7F;
        if idx < PERF_COMMON_LEN {
            self.perf[idx] = v;
        }
        self.change(0x10, 0x00, idx as u8, u16::from(v))
    }

    #[must_use]
    pub fn perf_c_wide(&self, idx: usize) -> u16 {
        let hi = u16::from(self.perf_c(idx) & 0x7F);
        let lo = u16::from(self.perf_c(idx + 1) & 0x7F);
        (hi << 7) | lo
    }

    pub fn set_perf_c_wide(&mut self, idx: usize, val: u16) -> [u8; 10] {
        let v = val.min(16383);
        if idx + 1 < PERF_COMMON_LEN {
            self.perf[idx] = ((v >> 7) & 0x7F) as u8;
            self.perf[idx + 1] = (v & 0x7F) as u8;
        }
        self.change(0x10, 0x00, idx as u8, v)
    }

    // ---- Performance FX helpers (idx 0..112 maps to 10 00 50..7F then 10 01 00..3F) ----
    #[must_use]
    pub fn perf_fx(&self, idx: usize) -> u8 {
        self.perf.get(PERF_FX_OFFSET + idx).copied().unwrap_or(0)
    }

    pub fn set_perf_fx(&mut self, idx: usize, val: u8) -> [u8; 10] {
        let v = val & 0x7F;
        if idx < PERF_FX_LEN {
            self.perf[PERF_FX_OFFSET + idx] = v;
        }
        let (am, al) = if idx < 48 {
            (0x00, 0x50 + idx as u8)
        } else {
            (0x01, (idx - 48) as u8)
        };
        self.change(0x10, am, al, u16::from(v))
    }

    #[must_use]
    pub fn perf_fx_wide(&self, idx: usize) -> u16 {
        let hi = u16::from(self.perf_fx(idx) & 0x7F);
        let lo = u16::from(self.perf_fx(idx + 1) & 0x7F);
        (hi << 7) | lo
    }

    pub fn set_perf_fx_wide(&mut self, idx: usize, val: u16) -> [u8; 10] {
        let v = val.min(16383);
        if idx + 1 < PERF_FX_LEN {
            self.perf[PERF_FX_OFFSET + idx] = ((v >> 7) & 0x7F) as u8;
            self.perf[PERF_FX_OFFSET + idx + 1] = (v & 0x7F) as u8;
        }
        let (am, al) = if idx < 48 {
            (0x00, 0x50 + idx as u8)
        } else {
            (0x01, (idx - 48) as u8)
        };
        self.change(0x10, am, al, v)
    }

    /// Raw 192-byte Performance Common+FX block expected by `FsvrDevice::effect_filter`/`effect_tail`.
    #[must_use]
    pub fn perf_common_and_fx(&self) -> &[u8] {
        &self.perf[..192]
    }

    // ---- Performance Part helpers (part 0..4, idx 0..52 -> ah = 0x30+part) ----
    #[must_use]
    pub fn part(&self, part: usize, idx: usize) -> u8 {
        if part < 4 && idx < PART_LEN {
            self.perf[PART_OFFSET + part * PART_LEN + idx]
        } else {
            0
        }
    }

    pub fn set_part(&mut self, part: usize, idx: usize, val: u8) -> [u8; 10] {
        let p = part.min(3);
        let v = val & 0x7F;
        if idx < PART_LEN {
            self.perf[PART_OFFSET + p * PART_LEN + idx] = v;
        }
        self.change(0x30 + p as u8, 0x00, idx as u8, u16::from(v))
    }

    /// Let only `part` sound, on the performance's channel, every key and every velocity, without a
    /// formant sequence. Parts turned off keep their bank and voice, as with the switch on the PARTS
    /// page.
    pub fn solo_part(&mut self, part: usize) {
        const OFF: u8 = 0x7F;
        for other in (0..4).filter(|&p| p != part) {
            self.set_part(other, 0x04, OFF);
        }
        // The performance's channel: in some, such as drum kits, every part has its own.
        self.set_part(part, 0x03, OFF);
        self.set_part(part, 0x04, 0x10);
        self.set_part(part, 0x01, self.part(part, 0x01).max(1)); // a bank, or the part is off
        for (limit, open) in [(0x0F, 0), (0x10, 127), (0x2A, 1), (0x2B, 127)] {
            self.set_part(part, limit, open);
        }
        self.set_perf_c(0x15, 0);
    }

    // ---- Voice Common helpers (part 0..4, idx 0..112 -> ah = 0x40+part) ----
    #[must_use]
    pub fn voice_name(&self, part: usize) -> String {
        let p = part.min(3);
        String::from_utf8_lossy(&self.voices[p][..10])
            .trim_end()
            .to_owned()
    }

    pub fn set_voice_name(&mut self, part: usize, name: &str) {
        let p = part.min(3);
        let mut buf = [b' '; 10];
        for (dst, ch) in buf.iter_mut().zip(name.bytes()) {
            *dst = if (0x20..=0x7D).contains(&ch) {
                ch
            } else {
                b' '
            };
        }
        self.voices[p][..10].copy_from_slice(&buf);
    }

    #[must_use]
    pub fn voice(&self, part: usize, idx: usize) -> u8 {
        if part < 4 && idx < VOICE_COMMON_LEN {
            self.voices[part][idx]
        } else {
            0
        }
    }

    pub fn set_voice(&mut self, part: usize, idx: usize, val: u8) -> [u8; 10] {
        let p = part.min(3);
        let v = val & 0x7F;
        if idx < VOICE_COMMON_LEN {
            self.voices[p][idx] = v;
        }
        self.change(0x40 + p as u8, 0x00, idx as u8, u16::from(v))
    }

    // ---- Operator helpers (part 0..4, op 0..8, idx 0..62 -> ah = 0x60+part, am = op) ----
    #[must_use]
    pub fn op(&self, part: usize, op: usize, idx: usize) -> u8 {
        if part < 4 && op < 8 && idx < OP_LEN {
            self.voices[part][VOICE_COMMON_LEN + op * OP_LEN + idx]
        } else {
            0
        }
    }

    pub fn set_op(&mut self, part: usize, op: usize, idx: usize, val: u8) -> [u8; 10] {
        let p = part.min(3);
        let o = op.min(7);
        let v = val & 0x7F;
        if idx < OP_LEN {
            self.voices[p][VOICE_COMMON_LEN + o * OP_LEN + idx] = v;
        }
        self.change(0x60 + p as u8, o as u8, idx as u8, u16::from(v))
    }

    #[must_use]
    pub fn op_bits(&self, part: usize, op: usize, idx: usize, shift: u8, width: u8) -> u8 {
        let mask = ((1u16 << width) - 1) as u8;
        (self.op(part, op, idx) >> shift) & mask
    }

    pub fn set_op_bits(
        &mut self,
        part: usize,
        op: usize,
        idx: usize,
        shift: u8,
        width: u8,
        val: u8,
    ) -> [u8; 10] {
        let mask = (((1u16 << width) - 1) as u8) << shift;
        let cur = self.op(part, op, idx);
        let next = (cur & !mask) | ((val << shift) & mask);
        self.set_op(part, op, idx, next)
    }

    #[must_use]
    pub fn voice_bits(&self, part: usize, idx: usize, shift: u8, width: u8) -> u8 {
        let mask = ((1u16 << width) - 1) as u8;
        (self.voice(part, idx) >> shift) & mask
    }

    pub fn set_voice_bits(
        &mut self,
        part: usize,
        idx: usize,
        shift: u8,
        width: u8,
        val: u8,
    ) -> [u8; 10] {
        let mask = (((1u16 << width) - 1) as u8) << shift;
        let cur = self.voice(part, idx);
        let next = (cur & !mask) | ((val << shift) & mask);
        self.set_voice(part, idx, next)
    }
}

/// One catalog entry extracted directly from a user-supplied 2 MB Yamaha FS1R v1.20 EPROM.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogEntry {
    pub index: usize,
    pub slot: String,
    pub name: String,
    pub category: String,
}

/// Real patch names and categories parsed directly from a 2 MB Yamaha FS1R v1.20 EPROM image
/// using the exact offsets in `vendor/FSVR/src/presets/rom.cpp`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EpromCatalog {
    pub perfs: Vec<CatalogEntry>,
    pub voices: Vec<CatalogEntry>,
    pub fseqs: Vec<CatalogEntry>,
}

fn clean_ascii(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            let ch = b & 0x7F;
            if (0x20..=0x7E).contains(&ch) {
                ch as char
            } else {
                ' '
            }
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

impl EpromCatalog {
    pub const EPROM_LEN: usize = 2_097_152;

    #[must_use]
    pub fn from_file(path: &std::path::Path) -> Option<Self> {
        let bytes = std::fs::read(path).ok()?;
        Self::from_bytes(bytes)
    }

    /// Whether a file looks like an FS1R EPROM: nearly all of the 384 performance names, in either
    /// byte order, have to be readable text. Rejects blank images and other 2 MB files.
    #[must_use]
    pub fn is_fs1r_image(d: &[u8]) -> bool {
        d.len() == Self::EPROM_LEN
            && (0..384)
                .filter(|i| {
                    let name = &d[0x00_A000 + i * 400..][..12];
                    name.iter().all(|b| (0x20..=0x7F).contains(b))
                        && name.iter().any(u8::is_ascii_alphanumeric)
                })
                .count()
                >= 360
    }

    #[must_use]
    pub fn from_bytes(mut d: Vec<u8>) -> Option<Self> {
        if d.len() != Self::EPROM_LEN {
            return None;
        }
        // Match FSVR's exact 16-bit word byte-swap detection (`vendor/FSVR/src/presets/rom.cpp:8`).
        if d[0x1C_8000..0x1C_8004] == [0, 0, 0, 4] {
            for [a, b] in d.as_chunks_mut::<2>().0 {
                std::mem::swap(a, b);
            }
        }

        let cats = crate::sysex::CATEGORIES;

        // 384 Performances: 0x00A000 + idx * 400 (12-byte name @ 0, category @ 0x0E)
        let perfs = (0..384usize)
            .map(|i| {
                let off = 0x00_A000 + i * 400;
                let bank = ["PrA", "PrB", "PrC"][i / 128];
                let num = (i % 128) + 1;
                let slot = format!("{bank} {num:03}");
                let raw_name = clean_ascii(&d[off..off + 12]);
                let name = if raw_name.is_empty() {
                    slot.clone()
                } else {
                    raw_name
                };
                let cat_idx = usize::from(d[off + 0x0E] & 0x7F).min(cats.len() - 1);
                CatalogEntry {
                    index: i,
                    slot,
                    name,
                    category: cats[cat_idx].to_owned(),
                }
            })
            .collect();

        // 1,408 Voices: 0..256 Native @ 0x05C280 + i*608 (10-byte name @ 0, cat @ 0x0E)
        //               256..1408 DX7 @ 0x030000 + (i-256)*155 (10-byte name @ 145)
        let voices = (0..1408usize)
            .map(|i| {
                let bank_char = (b'A' + (i / 128) as u8) as char;
                let num = (i % 128) + 1;
                let slot = format!("Pr{bank_char} {num:03}");
                let (raw_name, category) = if i < 256 {
                    let off = 0x05_C280 + i * 608;
                    let cat_idx = usize::from(d[off + 0x0E] & 0x7F).min(cats.len() - 1);
                    (
                        clean_ascii(&d[off..off + 10]),
                        format!("NATIVE · {}", cats[cat_idx]),
                    )
                } else {
                    let off = 0x03_0000 + (i - 256) * 155;
                    (clean_ascii(&d[off + 145..off + 155]), "DX7 BANK".to_owned())
                };
                let name = if raw_name.is_empty() {
                    slot.clone()
                } else {
                    raw_name
                };
                CatalogEntry {
                    index: i,
                    slot,
                    name,
                    category,
                }
            })
            .collect();

        // 90 Formant Sequences: 0..10 @ 0x100A00 + i*25632, 10..90 @ 0x083000 + (i-10)*6432
        // 8-byte name @ 0
        let fseqs = (0..90usize)
            .map(|i| {
                let off = if i < 10 {
                    0x10_0A00 + i * 25632
                } else {
                    0x08_3000 + (i - 10) * 6432
                };
                let raw_name = clean_ascii(&d[off..off + 8]);
                let frames = if i < 10 { 512 } else { 128 };
                let name = if raw_name.is_empty() {
                    format!("FSEQ {:02}", i + 1)
                } else {
                    raw_name
                };
                CatalogEntry {
                    index: i + 1,
                    slot: format!("Pre {:02}", i + 1),
                    name,
                    category: format!("{frames} FRAMES"),
                }
            })
            .collect();

        Some(Self {
            perfs,
            voices,
            fseqs,
        })
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::*;

    #[test]
    fn eprom_catalog_reads_names_and_handles_word_swap() {
        let mut raw = vec![0u8; EpromCatalog::EPROM_LEN];
        // Plant Performance 2 (PrA 003)
        let p_off = 0x00_A000 + 2 * 400;
        raw[p_off..p_off + 12].copy_from_slice(b"FS-Choir    ");
        raw[p_off + 0x0E] = 19; // VOCAL
        // Plant Native Voice 0 (PrA 001)
        raw[0x05_C280..0x05_C280 + 10].copy_from_slice(b"Ballad EP ");
        raw[0x05_C280 + 0x0E] = 1; // PIANO
        // Plant DX7 Voice 256 (PrC 001)
        raw[0x03_0000 + 145..0x03_0000 + 155].copy_from_slice(b"E.PIANO 1 ");
        // Plant Fseq 1 (index 0)
        raw[0x10_0A00..0x10_0A00 + 8].copy_from_slice(b"Vokodron");

        // Test unswapped
        let cat = EpromCatalog::from_bytes(raw.clone()).expect("catalog");
        assert_eq!(cat.perfs[2].name, "FS-Choir");
        assert_eq!(cat.perfs[2].category, "VOCAL");
        assert_eq!(cat.voices[0].name, "Ballad EP");
        assert_eq!(cat.voices[256].name, "E.PIANO 1");
        assert_eq!(cat.fseqs[0].name, "Vokodron");

        // Test byte-swapped (mark 0x1C8000..4 = [0,0,0,4] after swap)
        let mut swapped = raw;
        for ch in swapped.as_chunks_mut::<2>().0 {
            ch.swap(0, 1);
        }
        swapped[0x1C_8000..0x1C_8004].copy_from_slice(&[0, 0, 0, 4]);
        let cat2 = EpromCatalog::from_bytes(swapped).expect("swapped catalog");
        assert_eq!(cat2.perfs[2].name, "FS-Choir");
        assert_eq!(cat2.voices[0].name, "Ballad EP");
        assert_eq!(cat2.voices[256].name, "E.PIANO 1");
        assert_eq!(cat2.fseqs[0].name, "Vokodron");
    }
}
