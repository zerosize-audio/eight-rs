// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Raw C ABI declarations for the thin C++ bridge (`cpp/fsvr_c_api.cpp`) wrapping
//! `fsvr::Device`. Prefer the safe [`crate::FsvrDevice`] wrapper over calling these directly.

use std::ffi::{c_char, c_int};

#[repr(C)]
pub struct FsvrDeviceRaw {
    _private: [u8; 0],
}

#[repr(C)]
pub struct FsvrBankRaw {
    _private: [u8; 0],
}

/// One patch of a file, as `FsvrItem` in `cpp/fsvr_c_api.h`.
#[repr(C)]
pub struct FsvrItem {
    pub name: *const c_char,
    pub syx: *const u8,
    pub syx_len: usize,
    pub category: c_int,
    pub address: c_int,
    pub number: c_int,
    pub slot: c_int,
    pub for_voice: c_int,
    pub part_voice: [c_int; 4],
    pub fseq: c_int,
}

/// Moves a parameter, as `FsvrOffset` in FSVR's `engine/modulation.h`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct FsvrOffset {
    pub value: *const f32,
    pub scale: f32,
    pub at: u16,
    pub lo: u16,
    pub hi: u16,
    pub block: u8,
    pub part: u8,
    pub op: u8,
    pub shift: u8,
    pub width: u8,
    pub wide: u8,
}

/// What comes in and goes out while the engine renders, as `FsvrModulation` in FSVR's
/// `engine/modulation.h`.
#[repr(C)]
pub struct FsvrModulation {
    pub phase: [*const f32; 4],
    pub pitch: [*const f32; 4],
    pub formant: [*const f32; 4],
    pub cutoff: [*const f32; 4],
    pub level: [*const f32; 4],
    pub pan: [*const f32; 4],
    pub offsets: *const FsvrOffset,
    pub count: i32,
    pub voiced: [*mut f32; 8],
    pub unvoiced: [*mut f32; 8],
    pub part: [*mut f32; 4],
    pub lfo1: *mut f32,
    pub lfo2: *mut f32,
    pub pitch_eg: *mut f32,
    pub filter_eg: *mut f32,
    pub voiced_eg: [*mut f32; 8],
    pub unvoiced_eg: [*mut f32; 8],
    pub fseq: *mut f32,
}

unsafe extern "C" {
    pub fn fsvr_create() -> *mut FsvrDeviceRaw;
    pub fn fsvr_destroy(dev: *mut FsvrDeviceRaw);

    pub fn fsvr_set_sample_rate(dev: *mut FsvrDeviceRaw, host_rate: f64);
    pub fn fsvr_sample_rate(dev: *const FsvrDeviceRaw) -> f64;
    pub fn fsvr_process(
        dev: *mut FsvrDeviceRaw,
        out_l: *mut f32,
        out_r: *mut f32,
        num_samples: c_int,
    );
    pub fn fsvr_render(
        dev: *mut FsvrDeviceRaw,
        out_l: *mut f32,
        out_r: *mut f32,
        frames: c_int,
        modulation: *const FsvrModulation,
    );
    pub fn fsvr_read(
        dev: *mut FsvrDeviceRaw,
        out_l: *mut f32,
        out_r: *mut f32,
        num_samples: c_int,
    ) -> c_int;
    pub fn fsvr_feed(dev: *mut FsvrDeviceRaw, l: *const f32, r: *const f32, frames: c_int);
    pub fn fsvr_effect_type(dev: *const FsvrDeviceRaw, block: c_int) -> c_int;
    pub fn fsvr_set_gain(dev: *mut FsvrDeviceRaw, g: f64);
    pub fn fsvr_set_speed(dev: *mut FsvrDeviceRaw, speed: c_int);
    pub fn fsvr_set_filter_poly32(dev: *mut FsvrDeviceRaw, on: c_int);
    pub fn fsvr_set_polyphony(dev: *mut FsvrDeviceRaw, voices: c_int);
    pub fn fsvr_polyphony(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_set_bend14(dev: *mut FsvrDeviceRaw, on: c_int);
    pub fn fsvr_set_cutoff_glide(dev: *mut FsvrDeviceRaw, on: c_int);
    pub fn fsvr_set_fx_bypass(dev: *mut FsvrDeviceRaw, on: c_int);
    pub fn fsvr_force_channel(dev: *mut FsvrDeviceRaw, channel: c_int);

    pub fn fsvr_send_midi(dev: *mut FsvrDeviceRaw, bytes: *const u8, len: usize);
    pub fn fsvr_next_midi_out(dev: *mut FsvrDeviceRaw, out_buf: *mut u8, cap: usize) -> usize;
    pub fn fsvr_set_echo_parameters(dev: *mut FsvrDeviceRaw, on: c_int);
    pub fn fsvr_all_notes_off(dev: *mut FsvrDeviceRaw);

    pub fn fsvr_get_state(dev: *const FsvrDeviceRaw, out_buf: *mut u8, cap: usize) -> usize;
    pub fn fsvr_set_state(dev: *mut FsvrDeviceRaw, data: *const u8, len: usize) -> c_int;

    pub fn fsvr_load_rom(dev: *mut FsvrDeviceRaw, path: *const c_char) -> c_int;
    pub fn fsvr_rom_loaded(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_load_rom_performance(dev: *mut FsvrDeviceRaw, index: c_int) -> c_int;
    pub fn fsvr_load_rom_voice(dev: *mut FsvrDeviceRaw, part: c_int, index: c_int) -> c_int;
    pub fn fsvr_load_rom_fseq(dev: *mut FsvrDeviceRaw, number: c_int) -> c_int;
    pub fn fsvr_load_syx(
        dev: *mut FsvrDeviceRaw,
        data: *const u8,
        len: usize,
        pick: c_int,
        part: c_int,
    ) -> c_int;

    pub fn fsvr_performance_name(dev: *const FsvrDeviceRaw) -> *const c_char;
    pub fn fsvr_voice_name(dev: *const FsvrDeviceRaw, part: c_int) -> *const c_char;
    pub fn fsvr_algorithm(dev: *const FsvrDeviceRaw, part: c_int) -> c_int;
    pub fn fsvr_part_active(dev: *const FsvrDeviceRaw, part: c_int) -> c_int;
    pub fn fsvr_fseq_name(dev: *const FsvrDeviceRaw) -> *const c_char;
    pub fn fsvr_fseq_frames(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_fseq_frame(dev: *const FsvrDeviceRaw, step: c_int, out_50: *mut u8) -> c_int;
    pub fn fsvr_fseq_position(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_fseq_part(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_operator_wave(
        dev: *const FsvrDeviceRaw,
        part: c_int,
        op: c_int,
        out: *mut f32,
        n: c_int,
    );
    pub fn fsvr_active_voices(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_rendering_channels(dev: *const FsvrDeviceRaw) -> c_int;
    pub fn fsvr_levels(dev: *mut FsvrDeviceRaw, op_out: *mut f32, part_out: *mut f32);

    pub fn fsvr_effect_filter(
        common: *const u8,
        at: c_int,
        wide: c_int,
        hz: *const f64,
        n: c_int,
        db: *mut f64,
    ) -> c_int;
    pub fn fsvr_effect_tail(
        common: *const u8,
        block: c_int,
        n: c_int,
        hz: *const f64,
        bands: c_int,
        db: *mut f64,
        ms_out: *mut f64,
    ) -> c_int;

    pub fn fsvr_bank_read(data: *const u8, len: usize) -> *mut FsvrBankRaw;
    pub fn fsvr_bank_destroy(bank: *mut FsvrBankRaw);
    pub fn fsvr_bank_count(bank: *const FsvrBankRaw, kind: c_int) -> usize;
    pub fn fsvr_bank_item(
        bank: *const FsvrBankRaw,
        kind: c_int,
        index: usize,
        out: *mut FsvrItem,
    ) -> c_int;

    pub fn fsvr_simd() -> *const c_char;
    pub fn fsvr_self_test() -> c_int;
}
