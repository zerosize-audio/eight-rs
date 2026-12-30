// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! DAW parameters, persisted patch state, and authentic Yamaha FS1R panel `zerosize_ui::Skin`.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use eight_core::Fs1rState;
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::*;
use nih_plug_egui::EguiState;
use zerosize_ui::Skin;

use crate::engine::EngineDump;
use crate::os_files;
use crate::scale;
use crate::xmod::Seat;

/// Authentic Yamaha FS1R front-panel metallic slate-blue palette sampled from the real FS1R hardware:
/// - `ground`: `#38506B` (FS1R anodized slate-blue panel hue, deepened for WCAG AAA contrast)
/// - `ink`:    `#F5F9FF` (crisp silkscreen ice-white, `7.85:1` contrast)
/// - `accent`: `#FF9238` (iconic FS1R glowing orange front-panel LED, `3.73:1` contrast)
#[must_use]
pub fn fs1r_skin() -> Skin {
    Skin::from_hex(0x0038_506B, 0x00F5_F9FF, 0x00FF_9238)
}

pub const EDITOR_SIZE: (u32, u32) = scale::DESIGN_SIZE;

#[derive(Params)]
pub struct EightParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<EguiState>,

    /// Full FS1R `SysEx` bulk-dump hex string persisted inside DAW projects.
    #[persist = "patch-sysex"]
    pub persisted_sysex: PatchField,

    /// The synth's id, name and routes in XMOD.
    #[persist = "xmod"]
    pub xmod: Seat,

    /// E1: Hardware Knob 1 (CC 16)
    #[id = "knob1"]
    pub knob1: IntParam,
    /// E2: Hardware Knob 2 (CC 17)
    #[id = "knob2"]
    pub knob2: IntParam,
    /// E3: Hardware Knob 3 (CC 18)
    #[id = "knob3"]
    pub knob3: IntParam,
    /// E4: Hardware Knob 4 (CC 19)
    #[id = "knob4"]
    pub knob4: IntParam,
    /// E5: Part 1 Filter Cutoff Offset (CC 74)
    #[id = "cutoff"]
    pub cutoff: IntParam,
    /// E6: Part 1 Filter Resonance Offset (CC 71)
    #[id = "reso"]
    pub reso: IntParam,
    /// E7: Part 1 Formant Control (CC 14)
    #[id = "formant"]
    pub formant: IntParam,
    /// E8: Part 1 FM Control (CC 15)
    #[id = "fm_depth"]
    pub fm_depth: IntParam,

    /// Master FX Rack bypass switch
    #[id = "fx_bypass"]
    pub fx_bypass: BoolParam,

    // Macros of XMOD: they do nothing here, but every synth can follow them.
    #[id = "macro1"]
    pub macro1: FloatParam,
    #[id = "macro2"]
    pub macro2: FloatParam,
    #[id = "macro3"]
    pub macro3: FloatParam,
    #[id = "macro4"]
    pub macro4: FloatParam,
}

fn macro_param(name: &str) -> FloatParam {
    let range = FloatRange::Linear { min: 0.0, max: 1.0 };
    FloatParam::new(name, 0.0, range)
        .with_unit(" %")
        .with_value_to_string(formatters::v2s_f32_percentage(0))
        .with_string_to_value(formatters::s2v_f32_percentage())
}

impl Default for EightParams {
    fn default() -> Self {
        let settings = os_files::load_settings();
        let initial_size = scale::size_for(settings.ui_scale);
        let init_hex = hex_encode(&Fs1rState::init_template(0).to_sysex_stream());
        Self {
            editor_state: EguiState::from_size(initial_size.0, initial_size.1),
            persisted_sysex: PatchField::new(init_hex),
            xmod: Seat::default(),
            knob1: IntParam::new("Knob 1", 64, IntRange::Linear { min: 0, max: 127 }),
            knob2: IntParam::new("Knob 2", 64, IntRange::Linear { min: 0, max: 127 }),
            knob3: IntParam::new("Knob 3", 64, IntRange::Linear { min: 0, max: 127 }),
            knob4: IntParam::new("Knob 4", 64, IntRange::Linear { min: 0, max: 127 }),
            cutoff: IntParam::new("Cutoff", 64, IntRange::Linear { min: 0, max: 127 }),
            reso: IntParam::new("Resonance", 64, IntRange::Linear { min: 0, max: 127 }),
            formant: IntParam::new("Formant", 64, IntRange::Linear { min: 0, max: 127 }),
            fm_depth: IntParam::new("FM Depth", 64, IntRange::Linear { min: 0, max: 127 }),
            fx_bypass: BoolParam::new("FX Bypass", false),
            macro1: macro_param("Macro 1"),
            macro2: macro_param("Macro 2"),
            macro3: macro_param("Macro 3"),
            macro4: macro_param("Macro 4"),
        }
    }
}

/// The patch as the project saves it. A program change replaces the patch inside the engine, also
/// while the editor is closed, so reading this first takes over what the engine has.
pub struct PatchField {
    hex: Mutex<String>,
    engine: OnceLock<Arc<EngineDump>>,
    seen_rev: AtomicU64,
}

impl PatchField {
    fn new(hex: String) -> Self {
        Self {
            hex: Mutex::new(hex),
            engine: OnceLock::new(),
            seen_rev: AtomicU64::new(0),
        }
    }

    pub fn follow(&self, engine: Arc<EngineDump>) {
        let _ = self.engine.set(engine);
    }

    /// The caller's patch is newer than anything the engine changed before now.
    fn store(&self, hex: String) {
        if let Some(engine) = self.engine.get() {
            self.seen_rev.store(engine.rev(), Ordering::Release);
        }
        if let Ok(mut g) = self.hex.lock() {
            *g = hex;
        }
    }
}

impl PersistentField<'_, String> for PatchField {
    fn set(&self, new_value: String) {
        self.store(new_value);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&String) -> R,
    {
        if let Some(engine) = self.engine.get() {
            let rev = engine.rev();
            if rev != self.seen_rev.load(Ordering::Acquire)
                && let Some(patch) = engine.patch()
            {
                self.store(hex_encode(&patch.to_sysex_stream()));
            }
        }
        f(&self.hex.lock().expect("no code panics with this lock held"))
    }
}

impl EightParams {
    /// The macros' values.
    #[must_use]
    pub fn macros(&self) -> [f32; 4] {
        [&self.macro1, &self.macro2, &self.macro3, &self.macro4].map(FloatParam::value)
    }

    pub fn store_patch(&self, state: &Fs1rState) {
        self.persisted_sysex
            .store(hex_encode(&state.to_sysex_stream()));
    }

    #[must_use]
    pub fn load_patch(&self) -> Option<Fs1rState> {
        let bytes = self.persisted_sysex.map(|hex| hex_decode(hex))?;
        Fs1rState::from_sysex_stream(&bytes)
    }
}

#[must_use]
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0F) as usize] as char);
    }
    out
}

#[must_use]
pub fn hex_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(2) {
        return None;
    }
    let val = |c: u8| -> Option<u8> {
        match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        }
    };
    let (pairs, _) = b.as_chunks::<2>();
    let mut out = Vec::with_capacity(pairs.len());
    for &[hi, lo] in pairs {
        out.push((val(hi)? << 4) | val(lo)?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fs1r_skin_passes_zerosize_wcag_contrast_gates() {
        let skin = fs1r_skin();
        assert!(
            Skin::contrast(skin.ground, skin.ink) >= 7.0,
            "ground<->ink contrast = {}",
            Skin::contrast(skin.ground, skin.ink)
        );
        assert!(
            Skin::contrast(skin.ground, skin.ink_3()) >= 4.5,
            "ground<->ink_3 contrast = {}",
            Skin::contrast(skin.ground, skin.ink_3())
        );
        assert!(
            Skin::contrast(skin.ground, skin.line_hi()) >= 3.0,
            "ground<->line_hi contrast = {}",
            Skin::contrast(skin.ground, skin.line_hi())
        );
        assert!(
            Skin::contrast(skin.ground, skin.accent) >= 3.0,
            "ground<->accent contrast = {}",
            Skin::contrast(skin.ground, skin.accent)
        );
    }
}
