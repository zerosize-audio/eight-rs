// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Safe Rust wrapper around the [FSVR](https://github.com/musicastudio/FSVR) Yamaha FS1R
//! synthesis engine (`GPLv3`), plus typed FS1R `SysEx` and patch state modeling.

pub mod dac;
pub mod ffi;
pub mod fs1r_params;
pub mod igfx_map;
pub mod modulation;
pub mod patch;
pub mod patch_file;
pub mod sysex;

use std::ffi::{CStr, CString};
use std::path::Path;
use std::ptr::NonNull;

pub use modulation::Modulation;
pub use patch::Fs1rState;
pub use patch_file::PatchFile;

/// Native FS1R DAC sample rate (`48_000 Hz`).
pub const ENGINE_SAMPLE_RATE: f64 = 48_000.0;

/// The most frames that [`FsvrDevice::feed`] takes.
pub const FEED_FRAMES: usize = 256;

/// Safe owning handle to an `fsvr::Device` instance.
pub struct FsvrDevice {
    raw: NonNull<ffi::FsvrDeviceRaw>,
}

// SAFETY: `fsvr::Device` owns its entire synthesis state inside `std::unique_ptr<Impl>` with
// internal synchronization for MIDI/state calls, making exclusive ownership (`&mut self`) safe
// to transfer across threads.
unsafe impl Send for FsvrDevice {}

/// Convert a C string pointer returned by FSVR into a trimmed owned `String`.
///
/// # Safety
/// If `ptr` is non-null, it must point to a valid NUL-terminated C string alive for the call.
unsafe fn c_str_trimmed(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        // SAFETY: Caller guarantees `ptr` points to a valid NUL-terminated C string.
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .trim_end()
            .to_owned()
    }
}

impl Default for FsvrDevice {
    fn default() -> Self {
        Self::new()
    }
}

impl FsvrDevice {
    #[must_use]
    pub fn new() -> Self {
        let ptr = unsafe { ffi::fsvr_create() };
        let raw = NonNull::new(ptr).expect("fsvr_create returned null");
        Self { raw }
    }

    pub fn set_sample_rate(&mut self, host_rate: f64) {
        unsafe { ffi::fsvr_set_sample_rate(self.raw.as_ptr(), host_rate) };
    }

    #[must_use]
    pub fn sample_rate(&self) -> f64 {
        unsafe { ffi::fsvr_sample_rate(self.raw.as_ptr()) }
    }

    /// Render `out_l.len().min(out_r.len())` stereo samples from FSVR.
    pub fn process(&mut self, out_l: &mut [f32], out_r: &mut [f32]) {
        let n = out_l.len().min(out_r.len());
        if n == 0 {
            return;
        }
        let n_i32 = i32::try_from(n).unwrap_or(i32::MAX);
        unsafe {
            ffi::fsvr_process(
                self.raw.as_ptr(),
                out_l.as_mut_ptr(),
                out_r.as_mut_ptr(),
                n_i32,
            );
        }
    }

    /// Render at [`ENGINE_SAMPLE_RATE`] with what comes from other synths.
    ///
    /// # Panics
    /// If a side isn't as long as the modulation.
    pub fn render(&mut self, out: [&mut [f32]; 2], modulation: &mut Modulation) {
        let [l, r] = out;
        let frames = modulation.frames();
        assert!(l.len() == frames && r.len() == frames);
        if frames == 0 {
            return;
        }
        let raw = modulation.raw();
        // SAFETY: Both sides have `frames` frames, and `raw` points to buffers as long that
        // `modulation` borrows.
        unsafe {
            ffi::fsvr_render(
                self.raw.as_ptr(),
                l.as_mut_ptr(),
                r.as_mut_ptr(),
                frames as i32,
                raw,
            );
        }
    }

    /// Whether the host runs at the engine's rate, so that [`Self::render`] makes what it hears.
    #[must_use]
    pub fn is_native_rate(&self) -> bool {
        self.sample_rate() == ENGINE_SAMPLE_RATE
    }

    /// At any other rate: bring what [`Self::feed`] gave to the host's rate. Returns how many
    /// samples there are. If they are fewer than asked for, the engine needs more frames.
    pub fn read(&mut self, out_l: &mut [f32], out_r: &mut [f32]) -> usize {
        let n = out_l.len().min(out_r.len());
        let n = i32::try_from(n).unwrap_or(i32::MAX);
        // SAFETY: Both sides have at least `n` samples.
        let done =
            unsafe { ffi::fsvr_read(self.raw.as_ptr(), out_l.as_mut_ptr(), out_r.as_mut_ptr(), n) };
        done.unsigned_abs() as usize
    }

    /// The next frames for [`Self::read`], [`FEED_FRAMES`] at most.
    pub fn feed(&mut self, l: &[f32], r: &[f32]) {
        let n = l.len().min(r.len()).min(FEED_FRAMES);
        // SAFETY: Both sides have at least `n` frames.
        unsafe { ffi::fsvr_feed(self.raw.as_ptr(), l.as_ptr(), r.as_ptr(), n as i32) };
    }

    /// The types of the reverb, the variation and the insertion effect.
    #[must_use]
    pub fn effect_types(&self) -> [u8; 3] {
        [0, 1, 2].map(|block| unsafe { ffi::fsvr_effect_type(self.raw.as_ptr(), block) as u8 })
    }

    pub fn set_gain(&mut self, g: f64) {
        unsafe { ffi::fsvr_set_gain(self.raw.as_ptr(), g) };
    }

    /// Quality / Speed tier (`0` Full .. `3` Fastest).
    pub fn set_speed(&mut self, speed: i32) {
        unsafe { ffi::fsvr_set_speed(self.raw.as_ptr(), speed.clamp(0, 3)) };
    }

    pub fn set_filter_poly32(&mut self, on: bool) {
        unsafe { ffi::fsvr_set_filter_poly32(self.raw.as_ptr(), i32::from(on)) };
    }

    pub fn set_polyphony(&mut self, voices: i32) {
        unsafe { ffi::fsvr_set_polyphony(self.raw.as_ptr(), voices) };
    }

    #[must_use]
    pub fn polyphony(&self) -> i32 {
        unsafe { ffi::fsvr_polyphony(self.raw.as_ptr()) }
    }

    pub fn set_bend14(&mut self, on: bool) {
        unsafe { ffi::fsvr_set_bend14(self.raw.as_ptr(), i32::from(on)) };
    }

    pub fn set_cutoff_glide(&mut self, on: bool) {
        unsafe { ffi::fsvr_set_cutoff_glide(self.raw.as_ptr(), i32::from(on)) };
    }

    pub fn set_fx_bypass(&mut self, on: bool) {
        unsafe { ffi::fsvr_set_fx_bypass(self.raw.as_ptr(), i32::from(on)) };
    }

    pub fn force_channel(&mut self, channel: i32) {
        unsafe { ffi::fsvr_force_channel(self.raw.as_ptr(), channel) };
    }

    pub fn send_midi(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        unsafe { ffi::fsvr_send_midi(self.raw.as_ptr(), bytes.as_ptr(), bytes.len()) };
    }

    pub fn send_note_on(&mut self, ch: u8, note: u8, vel: u8) {
        self.send_midi(&[0x90 | (ch & 0x0F), note & 0x7F, vel & 0x7F]);
    }

    pub fn send_note_off(&mut self, ch: u8, note: u8) {
        self.send_midi(&[0x80 | (ch & 0x0F), note & 0x7F, 0]);
    }

    pub fn send_cc(&mut self, ch: u8, cc: u8, val: u8) {
        self.send_midi(&[0xB0 | (ch & 0x0F), cc & 0x7F, val & 0x7F]);
    }

    pub fn send_pitch_bend(&mut self, ch: u8, lsb: u8, msb: u8) {
        self.send_midi(&[0xE0 | (ch & 0x0F), lsb & 0x7F, msb & 0x7F]);
    }

    pub fn set_echo_parameters(&mut self, on: bool) {
        unsafe { ffi::fsvr_set_echo_parameters(self.raw.as_ptr(), i32::from(on)) };
    }

    pub fn all_notes_off(&mut self) {
        unsafe { ffi::fsvr_all_notes_off(self.raw.as_ptr()) };
    }

    #[must_use]
    pub fn next_midi_out(&mut self) -> Option<Vec<u8>> {
        // The longest message is a 512-frame Fseq dump, a little over 25 KB
        let mut buf = vec![0u8; 32 * 1024];
        let n = unsafe { ffi::fsvr_next_midi_out(self.raw.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        if n == 0 {
            None
        } else {
            buf.truncate(n.min(buf.len()));
            Some(buf)
        }
    }

    #[must_use]
    pub fn get_state_bytes(&self) -> Vec<u8> {
        let needed = unsafe { ffi::fsvr_get_state(self.raw.as_ptr(), std::ptr::null_mut(), 0) };
        let mut buf = vec![0u8; needed];
        if needed > 0 {
            unsafe { ffi::fsvr_get_state(self.raw.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        }
        buf
    }

    /// Write the state into `buf` and return its length, or `None` if it doesn't fit.
    pub fn get_state_into(&self, buf: &mut [u8]) -> Option<usize> {
        let n = unsafe { ffi::fsvr_get_state(self.raw.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        (n <= buf.len()).then_some(n)
    }

    #[must_use]
    pub fn get_state(&self) -> Fs1rState {
        let raw = self.get_state_bytes();
        Fs1rState::from_sysex_stream(&raw).unwrap_or_default()
    }

    pub fn set_state_bytes(&mut self, data: &[u8]) -> bool {
        if data.is_empty() {
            return false;
        }
        unsafe { ffi::fsvr_set_state(self.raw.as_ptr(), data.as_ptr(), data.len()) != 0 }
    }

    pub fn set_state(&mut self, state: &Fs1rState) -> bool {
        let bytes = state.to_sysex_stream();
        self.set_state_bytes(&bytes)
    }

    pub fn load_rom(&mut self, path: &Path) -> bool {
        let Ok(cpath) = CString::new(path.as_os_str().as_encoded_bytes()) else {
            return false;
        };
        unsafe { ffi::fsvr_load_rom(self.raw.as_ptr(), cpath.as_ptr()) != 0 }
    }

    #[must_use]
    pub fn rom_loaded(&self) -> bool {
        unsafe { ffi::fsvr_rom_loaded(self.raw.as_ptr()) != 0 }
    }

    pub fn load_rom_performance(&mut self, index: i32) -> bool {
        unsafe { ffi::fsvr_load_rom_performance(self.raw.as_ptr(), index) != 0 }
    }

    pub fn load_rom_voice(&mut self, part: i32, index: i32) -> bool {
        unsafe { ffi::fsvr_load_rom_voice(self.raw.as_ptr(), part, index) != 0 }
    }

    pub fn load_rom_fseq(&mut self, number: i32) -> bool {
        unsafe { ffi::fsvr_load_rom_fseq(self.raw.as_ptr(), number) != 0 }
    }

    pub fn load_syx(&mut self, data: &[u8], pick: i32, part: i32) -> bool {
        if data.is_empty() {
            return false;
        }
        unsafe { ffi::fsvr_load_syx(self.raw.as_ptr(), data.as_ptr(), data.len(), pick, part) != 0 }
    }

    #[must_use]
    pub fn performance_name(&self) -> String {
        unsafe { c_str_trimmed(ffi::fsvr_performance_name(self.raw.as_ptr())) }
    }

    #[must_use]
    pub fn voice_name(&self, part: usize) -> String {
        unsafe { c_str_trimmed(ffi::fsvr_voice_name(self.raw.as_ptr(), part.min(3) as i32)) }
    }

    #[must_use]
    pub fn algorithm(&self, part: usize) -> i32 {
        unsafe { ffi::fsvr_algorithm(self.raw.as_ptr(), part.min(3) as i32) }
    }

    #[must_use]
    pub fn part_active(&self, part: usize) -> bool {
        unsafe { ffi::fsvr_part_active(self.raw.as_ptr(), part.min(3) as i32) != 0 }
    }

    #[must_use]
    pub fn fseq_name(&self) -> String {
        unsafe { c_str_trimmed(ffi::fsvr_fseq_name(self.raw.as_ptr())) }
    }

    #[must_use]
    pub fn fseq_frames(&self) -> i32 {
        unsafe { ffi::fsvr_fseq_frames(self.raw.as_ptr()) }
    }

    #[must_use]
    pub fn fseq_frame(&self, step: i32) -> Option<[u8; 50]> {
        let mut out = [0u8; 50];
        let ok = unsafe { ffi::fsvr_fseq_frame(self.raw.as_ptr(), step, out.as_mut_ptr()) != 0 };
        ok.then_some(out)
    }

    #[must_use]
    pub fn fseq_position(&self) -> i32 {
        unsafe { ffi::fsvr_fseq_position(self.raw.as_ptr()) }
    }

    #[must_use]
    pub fn fseq_part(&self) -> i32 {
        unsafe { ffi::fsvr_fseq_part(self.raw.as_ptr()) }
    }

    pub fn operator_wave(&self, part: usize, op: usize, out: &mut [f32]) {
        if out.is_empty() {
            return;
        }
        let n_i32 = i32::try_from(out.len()).unwrap_or(i32::MAX);
        unsafe {
            ffi::fsvr_operator_wave(
                self.raw.as_ptr(),
                part.min(3) as i32,
                op.min(7) as i32,
                out.as_mut_ptr(),
                n_i32,
            );
        }
    }

    #[must_use]
    pub fn active_voices(&self) -> i32 {
        unsafe { ffi::fsvr_active_voices(self.raw.as_ptr()) }
    }

    #[must_use]
    pub fn rendering_channels(&self) -> i32 {
        unsafe { ffi::fsvr_rendering_channels(self.raw.as_ptr()) }
    }

    /// Returns `(op_levels[part][voiced=0|unvoiced=1][op], part_peaks[4])`.
    pub fn levels(&mut self) -> ([[[f32; 8]; 2]; 4], [f32; 4]) {
        let mut flat = [0.0f32; 64];
        let mut parts = [0.0f32; 4];
        unsafe { ffi::fsvr_levels(self.raw.as_ptr(), flat.as_mut_ptr(), parts.as_mut_ptr()) };
        let op = std::array::from_fn(|p| {
            std::array::from_fn(|vu| std::array::from_fn(|o| flat[(p * 2 + vu) * 8 + o]))
        });
        (op, parts)
    }

    #[must_use]
    pub fn effect_filter(common_192: &[u8], at: i32, wide: bool, hz: &[f64]) -> Option<Vec<f64>> {
        if common_192.len() < 192 || hz.is_empty() {
            return None;
        }
        let n_i32 = i32::try_from(hz.len()).ok()?;
        let mut db = vec![0.0f64; hz.len()];
        let ok = unsafe {
            ffi::fsvr_effect_filter(
                common_192.as_ptr(),
                at,
                i32::from(wide),
                hz.as_ptr(),
                n_i32,
                db.as_mut_ptr(),
            ) != 0
        };
        ok.then_some(db)
    }

    #[must_use]
    pub fn simd_name() -> &'static str {
        let ptr = unsafe { ffi::fsvr_simd() };
        if ptr.is_null() {
            "unknown"
        } else {
            unsafe { CStr::from_ptr(ptr) }.to_str().unwrap_or("unknown")
        }
    }

    /// Run upstream FSVR's built-in engine self-test suite. Returns `0` when all checks pass.
    #[must_use]
    pub fn self_test() -> i32 {
        unsafe { ffi::fsvr_self_test() }
    }
}

impl Drop for FsvrDevice {
    fn drop(&mut self) {
        unsafe { ffi::fsvr_destroy(self.raw.as_ptr()) };
    }
}
