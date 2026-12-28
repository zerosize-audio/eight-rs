// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The patches in a `.syx` file, read by FSVR's own reader: FS1R bulk dumps, DX7 voices and
//! 32-voice banks, and DX7II and TX802 performances.

use std::ptr::NonNull;

use crate::ffi;

/// Address of the edit buffer's performance, and of the voice of its first part.
const EDIT_PERFORMANCE: u8 = 0x10;
const EDIT_VOICE: u8 = 0x40;
const EDIT_FSEQ: u8 = 0x60;

/// One performance, voice or Fseq of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileItem {
    pub name: String,
    /// The FS1R's category. A DX patch has none.
    pub category: Option<usize>,
    /// The high address byte of an FS1R bulk dump, 0 for a DX voice.
    pub address: u8,
    /// The place in an internal bank of the FS1R, or in a DX bank, from 0.
    pub number: Option<usize>,
    /// The messages that load it, one by one.
    pub messages: Vec<Vec<u8>>,
    /// In a 32-voice DX bank.
    in_dx_bank: bool,
}

/// A performance, with the voices and the Fseq that came with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FilePerformance {
    pub item: FileItem,
    /// Indices into [`PatchFile::voices`].
    pub part_voices: [Option<usize>; 4],
    /// Index into [`PatchFile::fseqs`].
    pub fseq: Option<usize>,
}

/// A patch to pick from a file. The numbers are indices into the lists of [`PatchFile`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileEntry {
    Performance(usize),
    Voice(usize),
    Fseq(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PatchFile {
    pub performances: Vec<FilePerformance>,
    pub voices: Vec<FileItem>,
    pub fseqs: Vec<FileItem>,
    /// What the file offers: everything but the voices and the Fseq that belong to a performance.
    pub entries: Vec<FileEntry>,
}

struct RawBank(NonNull<ffi::FsvrBankRaw>);

impl Drop for RawBank {
    fn drop(&mut self) {
        // SAFETY: The pointer came from `fsvr_bank_read` and is dropped once.
        unsafe { ffi::fsvr_bank_destroy(self.0.as_ptr()) };
    }
}

impl RawBank {
    fn items(&self, kind: i32) -> impl Iterator<Item = (FileItem, ffi::FsvrItem)> {
        // SAFETY: The bank is alive.
        let count = unsafe { ffi::fsvr_bank_count(self.0.as_ptr(), kind) };
        (0..count).filter_map(move |index| {
            let mut raw = ffi::FsvrItem {
                name: std::ptr::null(),
                syx: std::ptr::null(),
                syx_len: 0,
                category: -1,
                address: 0,
                number: -1,
                slot: -1,
                for_voice: 0,
                part_voice: [-1; 4],
                fseq: -1,
            };
            // SAFETY: The bank is alive, and `raw` is a writable `FsvrItem`.
            let found = unsafe { ffi::fsvr_bank_item(self.0.as_ptr(), kind, index, &raw mut raw) };
            if found == 0 || raw.syx.is_null() {
                return None;
            }
            // SAFETY: Both pointers go into the bank, which is alive and unchanged.
            let (name, syx) = unsafe {
                (
                    crate::c_str_trimmed(raw.name),
                    std::slice::from_raw_parts(raw.syx, raw.syx_len),
                )
            };
            let item = FileItem {
                name,
                category: usize::try_from(raw.category).ok(),
                address: u8::try_from(raw.address).unwrap_or(0),
                number: usize::try_from(raw.number.max(raw.slot)).ok(),
                messages: syx
                    .split_inclusive(|&b| b == 0xF7)
                    .map(<[u8]>::to_vec)
                    .collect(),
                in_dx_bank: raw.slot >= 0,
            };
            Some((item, raw))
        })
    }
}

impl PatchFile {
    /// Read a file. It has no entries if there is no patch in it.
    #[must_use]
    pub fn read(data: &[u8]) -> Self {
        // SAFETY: The pointer and length are those of `data`.
        let raw = unsafe { ffi::fsvr_bank_read(data.as_ptr(), data.len()) };
        let Some(bank) = NonNull::new(raw).map(RawBank) else {
            return Self::default();
        };
        let mut file = Self {
            // The reader also makes a performance for each DX voice, which the voice does here.
            performances: bank
                .items(0)
                .filter(|(_, raw)| raw.for_voice == 0)
                .map(|(item, raw)| FilePerformance {
                    item,
                    part_voices: raw.part_voice.map(|v| usize::try_from(v).ok()),
                    fseq: usize::try_from(raw.fseq).ok(),
                })
                .collect(),
            voices: bank.items(1).map(|(item, _)| item).collect(),
            fseqs: bank.items(2).map(|(item, _)| item).collect(),
            entries: Vec::new(),
        };
        file.complete_edit_buffer();
        file.list_entries();
        file
    }

    /// The reader takes the edit buffer's voices and Fseq as the performance's if they come after
    /// it. With one performance in the file, they are its own in any order.
    fn complete_edit_buffer(&mut self) {
        let [perf] = &mut self.performances[..] else {
            return;
        };
        if perf.item.address != EDIT_PERFORMANCE {
            return;
        }
        for (part, voice) in (EDIT_VOICE..).zip(&mut perf.part_voices) {
            if voice.is_none() {
                *voice = self.voices.iter().position(|v| v.address == part);
            }
        }
        if perf.fseq.is_none() {
            perf.fseq = self.fseqs.iter().position(|f| f.address == EDIT_FSEQ);
        }
    }

    fn list_entries(&mut self) {
        let owned_voice = |i: usize| {
            self.performances
                .iter()
                .any(|p| p.part_voices.contains(&Some(i)))
        };
        let owned_fseq = |i: usize| self.performances.iter().any(|p| p.fseq == Some(i));
        // A voice of a bank can be picked by itself, also if a performance plays it.
        let voices = (0..self.voices.len())
            .filter(|&i| self.voices[i].in_dx_bank || !owned_voice(i))
            .map(FileEntry::Voice);
        let fseqs = (0..self.fseqs.len())
            .filter(|&i| self.fseqs[i].address != EDIT_FSEQ || !owned_fseq(i))
            .map(FileEntry::Fseq);
        self.entries = (0..self.performances.len())
            .map(FileEntry::Performance)
            .chain(voices)
            .chain(fseqs)
            .collect();
    }

    #[must_use]
    pub fn item(&self, entry: FileEntry) -> &FileItem {
        match entry {
            FileEntry::Performance(i) => &self.performances[i].item,
            FileEntry::Voice(i) => &self.voices[i],
            FileEntry::Fseq(i) => &self.fseqs[i],
        }
    }
}
