// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! An FSVR device of the editor's own, never played. Everything that changes a whole patch runs
//! here first: EPROM patches, `.syx` files and effect types, whose defaults the engine fills in.
//! The result is the exact patch the engine will have, so what is shown, saved and heard agree, and
//! the audio thread neither reads files nor parses them.

use std::path::Path;

use eight_core::{Fs1rState, FsvrDevice};

use crate::os_files::UserSettings;

/// Length of an Fseq with the fewest frames: a 32-byte header and 128 frames of 50 bytes.
const SHORT_FSEQ_LEN: usize = 32 + 128 * 50;

/// What a `.syx` file had in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Imported {
    /// Messages that were loaded.
    pub loaded: usize,
    /// Further patches in the file that were left alone, as in a bank.
    pub skipped: usize,
}

pub struct Workbench {
    dev: FsvrDevice,
}

impl Default for Workbench {
    fn default() -> Self {
        Self::new()
    }
}

impl Workbench {
    #[must_use]
    pub fn new() -> Self {
        Self {
            dev: FsvrDevice::new(),
        }
    }

    pub fn load_rom(&mut self, path: &Path) -> bool {
        self.dev.load_rom(path)
    }

    #[must_use]
    pub fn rom_loaded(&self) -> bool {
        self.dev.rom_loaded()
    }

    /// Run `change` on `patch` inside the device. `patch` is left alone if `change` returns false.
    fn apply(
        &mut self,
        patch: &mut Fs1rState,
        change: impl FnOnce(&mut FsvrDevice) -> bool,
    ) -> bool {
        // The device keeps its last Fseq when a patch has none, so give it a blank one to tell the
        // two apart afterwards.
        let blank = vec![0u8; SHORT_FSEQ_LEN];
        let mut start = patch.clone();
        start.fseq_raw.get_or_insert_with(|| blank.clone());
        if !self.dev.set_state(&start) || !change(&mut self.dev) {
            return false;
        }
        let mut next = self.dev.get_state();
        if next.fseq_raw.as_ref() == Some(&blank) {
            next.fseq_raw = None;
        }
        *patch = next;
        true
    }

    /// Apply one parameter change message, with whatever else the engine changes because of it.
    pub fn param(&mut self, patch: &mut Fs1rState, message: &[u8]) {
        self.apply(patch, |dev| {
            dev.send_midi(message);
            true
        });
    }

    pub fn rom_performance(&mut self, patch: &mut Fs1rState, index: usize) -> bool {
        self.apply(patch, |dev| dev.load_rom_performance(index as i32))
    }

    pub fn rom_voice(&mut self, patch: &mut Fs1rState, part: usize, index: usize) -> bool {
        if !self.apply(patch, |dev| dev.load_rom_voice(part as i32, index as i32)) {
            return false;
        }
        if part == 0 {
            let name = patch.voice_name(0);
            if !name.is_empty() {
                patch.set_perf_name(&name);
            }
        }
        true
    }

    /// Select preset Fseq `number` (1 to 90), on part 1 if no part plays one yet.
    pub fn rom_fseq(&mut self, patch: &mut Fs1rState, number: usize) -> bool {
        if !self.rom_loaded() || !(1..=90).contains(&number) {
            return false;
        }
        let mut edited = patch.clone();
        if edited.fseq_part().is_none() {
            edited.set_perf_c(0x15, 1);
        }
        let bank = edited.set_perf_c(0x16, 1);
        let number = edited.set_perf_c(0x17, (number - 1) as u8);
        if !self.apply(&mut edited, |dev| {
            dev.send_midi(&bank);
            dev.send_midi(&number);
            true
        }) {
            return false;
        }
        *patch = edited;
        true
    }

    /// Load a `.syx` file. A dump of the edit buffer (a performance, its voices and its Fseq) loads
    /// whole. From a bank, only the first patch loads: a voice goes to `part`.
    pub fn import(&mut self, patch: &mut Fs1rState, data: &[u8], part: usize) -> Option<Imported> {
        let messages = split_sysex(data);
        let mut chosen: Vec<&[u8]> = Vec::new();
        let mut skipped = 0;
        let has_edit_buffer = messages.iter().any(|m| slot(m) == Slot::Edit);
        for (i, message) in messages.iter().enumerate() {
            let wanted = match slot(message) {
                Slot::None => continue,
                Slot::Edit => !chosen.iter().any(|c| c[6] == message[6]),
                Slot::Bank | Slot::Dx7 => !has_edit_buffer && chosen.is_empty(),
            };
            if !wanted {
                skipped += 1;
                continue;
            }
            // A DX7 voice's extra parameters come in a message just before it.
            if slot(message) == Slot::Dx7
                && let Some(extra) = i.checked_sub(1).map(|k| messages[k])
                && extra.get(3..6) == Some(&[0x05, 0x00, 0x31])
            {
                chosen.push(extra);
            }
            chosen.push(message);
        }
        // A performance names the voices of its parts, so it goes in before the voices do.
        chosen.sort_by_key(|m| !(m[3] == 0x5E && matches!(m[6], 0x10 | 0x11)));

        let is_fseq = |m: &[u8]| m[3] == 0x5E && matches!(m[6], 0x60 | 0x61 | 0x70);
        let has_performance = chosen
            .iter()
            .any(|m| m[3] == 0x5E && matches!(m[6], 0x10 | 0x11));
        let mut loaded = 0;
        let mut lone_fseq = false;
        let ok = self.apply(patch, |dev| {
            for message in &chosen {
                if dev.load_syx(message, 0, part as i32) {
                    loaded += 1;
                    if is_fseq(message) && !has_performance {
                        // Sent as the current Fseq, it also brings its own loop and pitch settings.
                        let mut current = message.to_vec();
                        current[6] = 0x60;
                        dev.send_midi(&current);
                        lone_fseq = true;
                    }
                }
            }
            loaded > 0
        });
        if !ok {
            return None;
        }
        if lone_fseq {
            // The engine plays a loaded Fseq on part 1 if no part has one, but a saved patch goes
            // by these bytes: the part, and the bank that says the Fseq is the patch's own.
            if patch.fseq_part().is_none() {
                patch.set_perf_c(0x15, 1);
            }
            patch.set_perf_c(0x16, 0);
        }
        Some(Imported { loaded, skipped })
    }
}

/// Where a bulk dump goes on the FS1R.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// The edit buffer: the current performance, a part's voice or the current Fseq.
    Edit,
    /// A numbered place in an internal bank.
    Bank,
    Dx7,
    /// Not a patch.
    None,
}

fn slot(message: &[u8]) -> Slot {
    if message.len() < 12 || message[1] != 0x43 || message[2] & 0xF0 != 0 {
        return Slot::None;
    }
    match (message[3], message[4], message[5], message[6]) {
        (0x5E, _, _, 0x10 | 0x40..=0x43 | 0x60) => Slot::Edit,
        (0x5E, _, _, 0x11 | 0x51 | 0x61 | 0x70) => Slot::Bank,
        (0x00, 0x01, 0x1B, _) => Slot::Dx7,
        _ => Slot::None,
    }
}

fn split_sysex(data: &[u8]) -> Vec<&[u8]> {
    let mut out = Vec::new();
    let mut rest = data;
    while let Some(start) = rest.iter().position(|&b| b == 0xF0) {
        rest = &rest[start..];
        let Some(end) = rest.iter().position(|&b| b == 0xF7) else {
            break;
        };
        out.push(&rest[..=end]);
        rest = &rest[end + 1..];
    }
    out
}

/// A device ready to take over from the one that is playing, with the EPROM image loaded.
#[must_use]
pub fn device_with_rom(
    eprom: &Path,
    settings: &UserSettings,
    patch: &Fs1rState,
    fx_bypass: bool,
    sample_rate: f64,
) -> Option<FsvrDevice> {
    let mut dev = FsvrDevice::new();
    if !dev.load_rom(eprom) {
        return None;
    }
    dev.set_sample_rate(sample_rate);
    configure(&mut dev, settings);
    dev.set_fx_bypass(fx_bypass);
    dev.set_state(patch);
    Some(dev)
}

pub fn configure(dev: &mut FsvrDevice, settings: &UserSettings) {
    dev.set_polyphony(settings.polyphony);
    dev.set_filter_poly32(settings.filter_poly32);
    dev.set_speed(settings.speed_tier);
    dev.set_bend14(settings.bend14);
    dev.set_cutoff_glide(settings.cutoff_glide);
}
