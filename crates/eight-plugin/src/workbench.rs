// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! An FSVR device of the editor's own, never played. Everything that changes a whole patch runs
//! here first: EPROM patches, `.syx` files and effect types, whose defaults the engine fills in.
//! The result is the exact patch the engine will have, so what is shown, saved and heard agree, and
//! the audio thread neither reads files nor parses them.

use std::path::Path;

use eight_core::patch_file::{FileEntry, FileItem, FilePerformance};
use eight_core::{Fs1rState, FsvrDevice, PatchFile};

use crate::os_files::UserSettings;

/// Length of an Fseq with the fewest frames: a 32-byte header and 128 frames of 50 bytes.
const SHORT_FSEQ_LEN: usize = 32 + 128 * 50;

/// A patch loaded from a `.syx` file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// It is a performance whose voices or Fseq are neither in the file nor in a loaded EPROM.
    pub incomplete: bool,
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
        name_after_voice(patch, part);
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

    /// Load one patch of a `.syx` file. A voice goes to `part`.
    pub fn file_entry(
        &mut self,
        patch: &mut Fs1rState,
        file: &PatchFile,
        entry: FileEntry,
        part: usize,
    ) -> Option<Loaded> {
        match entry {
            FileEntry::Performance(i) => self.file_performance(patch, file, &file.performances[i]),
            FileEntry::Voice(i) => {
                if !self.apply(patch, |dev| load_voice(dev, &file.voices[i], part)) {
                    return None;
                }
                name_after_voice(patch, part);
                Some(Loaded { incomplete: false })
            }
            FileEntry::Fseq(i) => {
                if !self.apply(patch, |dev| load_fseq(dev, &file.fseqs[i], true)) {
                    return None;
                }
                // The engine plays a loaded Fseq on part 1 if no part has one, but a saved patch
                // goes by these bytes: the part, and the bank that says the Fseq is the patch's own.
                if patch.fseq_part().is_none() {
                    patch.set_perf_c(0x15, 1);
                }
                patch.set_perf_c(0x16, 0);
                Some(Loaded { incomplete: false })
            }
        }
    }

    fn file_performance(
        &mut self,
        patch: &mut Fs1rState,
        file: &PatchFile,
        perf: &FilePerformance,
    ) -> Option<Loaded> {
        let rom = self.rom_loaded();
        let mut incomplete = false;
        // The last patch's Fseq isn't this one's.
        let mut next = patch.clone();
        next.fseq_raw = None;
        let ok = self.apply(&mut next, |dev| {
            if !load_all(dev, &perf.item, 0) {
                return false;
            }
            // The performance as it now is, to see which voices it names.
            let named = dev.get_state();
            for (part, own) in perf.part_voices.iter().enumerate() {
                let (bank, number) = (named.part(part, 0x01), named.part(part, 0x02));
                let voice = own.or_else(|| {
                    let place = Some(usize::from(number));
                    (bank == INTERNAL)
                        .then(|| file.voices.iter().position(|v| is_internal(v, 0x51, place)))
                        .flatten()
                });
                let off = bank == 0 || named.part(part, 0x04) == CHANNEL_OFF;
                match voice {
                    Some(i) => incomplete |= !load_voice(dev, &file.voices[i], part),
                    None => incomplete |= !off && (bank == INTERNAL || !rom),
                }
            }
            let own_fseq = named.perf_c(0x16) & 1 == 0;
            let place = Some(usize::from(named.perf_c(0x17)));
            let fseq = perf.fseq.or_else(|| {
                (own_fseq && named.fseq_part().is_some())
                    .then(|| file.fseqs.iter().position(|f| is_internal(f, 0x61, place)))
                    .flatten()
            });
            match fseq {
                Some(i) => incomplete |= !load_fseq(dev, &file.fseqs[i], false),
                None => incomplete |= named.fseq_part().is_some() && (own_fseq || !rom),
            }
            true
        });
        if !ok {
            return None;
        }
        *patch = next;
        Some(Loaded { incomplete })
    }
}

/// The part's bank byte for the internal voices, and its channel byte for a part that is off.
const INTERNAL: u8 = 1;
const CHANNEL_OFF: u8 = 0x7F;

/// A bulk dump of place `number` in the internal bank at `address`.
fn is_internal(item: &FileItem, address: u8, number: Option<usize>) -> bool {
    item.address == address && item.number == number
}

fn load_all(dev: &mut FsvrDevice, item: &FileItem, part: usize) -> bool {
    // A DX voice's extra parameters come in a message of their own, which by itself loads nothing.
    item.messages
        .iter()
        .any(|m| dev.load_syx(m, 0, part as i32))
}

fn load_voice(dev: &mut FsvrDevice, voice: &FileItem, part: usize) -> bool {
    if voice.address == 0 {
        return load_all(dev, voice, part);
    }
    // A dump of a part's voice names that part. As one of the internal bank, it goes where it's told.
    let mut voice = voice.clone();
    voice.messages[0][6] = 0x51;
    load_all(dev, &voice, part)
}

/// `with_settings` also takes over the Fseq's own loop and pitch settings, as for the current Fseq.
fn load_fseq(dev: &mut FsvrDevice, fseq: &FileItem, with_settings: bool) -> bool {
    if !load_all(dev, fseq, 0) {
        return false;
    }
    if with_settings {
        let mut current = fseq.messages[0].clone();
        current[6] = 0x60;
        dev.send_midi(&current);
    }
    true
}

/// A voice on part 1 gives the performance its name.
fn name_after_voice(patch: &mut Fs1rState, part: usize) {
    let name = patch.voice_name(0);
    if part == 0 && !name.is_empty() {
        patch.set_perf_name(&name);
    }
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
