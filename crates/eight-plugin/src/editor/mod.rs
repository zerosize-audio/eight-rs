// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Unified `zerosize-ui` editor for **eight-rs** (Yamaha FS1R on FSVR core).

pub mod analyzer;
mod keys;
pub mod page_all;
pub mod page_filter;
pub mod page_formant;
pub mod page_fx;
pub mod page_home;
pub mod page_ops;
pub mod page_parts;
pub mod page_programs;
pub mod page_setup;
pub mod window;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant};

use egui::{
    self, Align2, CornerRadius, CursorIcon, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, vec2,
};
use eight_core::fs1r_params::{Param, Target};
use eight_core::patch::EpromCatalog;
use eight_core::{Fs1rState, PatchFile};
use nice_plug::prelude::ParamSetter;
use zerosize_ui::{
    Button, Capsule, Header, Icon, Knob, KnobSize, KnobStyle, PopupList, Readout, Skin, Spread,
    TabBar, Type, entry, metrics, paint_tracked,
};

use crate::bg3d::Bg3d;
use crate::engine::{EngineCmd, Shared, Telemetry};
use crate::igfx::ui::IgfxUiState;
use crate::os_files::{self, Picked, UserSettings};
use crate::params::EightParams;
use crate::scale;
use crate::value_entry;
use crate::workbench::{self, Workbench};

pub const TAB_NAMES: [&str; 11] = [
    "HOME",
    "PROGRAMS",
    "PARTS",
    "OPS",
    "FORMANT",
    "FILTER",
    "FX",
    "XMOD",
    "ALL PARAMS",
    "ANALYZER",
    "SETUP",
];

/// The user guide: `docs/index.html`, which `.github/workflows/pages.yml` publishes.
pub const GUIDE: &str = "https://zerosize-audio.github.io/eight-rs/";

/// The part of the guide about the page `tab`.
#[must_use]
pub fn guide(tab: usize) -> String {
    format!(
        "{GUIDE}#{}",
        TAB_NAMES[tab].to_lowercase().replace(' ', "-")
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Page {
    Home = 0,
    Programs = 1,
    Parts = 2,
    Ops = 3,
    Formant = 4,
    Filter = 5,
    Fx = 6,
    Xmod = 7,
    AllParams = 8,
    Analyzer = 9,
    Setup = 10,
}

impl Page {
    #[must_use]
    pub fn from_index(i: usize) -> Self {
        match i {
            0 => Self::Home,
            1 => Self::Programs,
            2 => Self::Parts,
            3 => Self::Ops,
            4 => Self::Formant,
            5 => Self::Filter,
            6 => Self::Fx,
            7 => Self::Xmod,
            8 => Self::AllParams,
            9 => Self::Analyzer,
            _ => Self::Setup,
        }
    }
}

/// The last imported `.syx` file.
pub struct OpenFile {
    pub name: String,
    pub patches: PatchFile,
    /// The entry loaded last, until something else is.
    pub loaded: Option<usize>,
}

/// How often the editor looks for news while nothing on it moves.
const AT_REST: Duration = Duration::from_millis(100);

pub struct EditorUi {
    pub shared: Arc<Shared>,
    pub params: Arc<EightParams>,
    pub bg3d: Bg3d,
    pub analyzer: analyzer::AnalyzerState,
    pub page: usize,
    pub patch: Fs1rState,
    pub reference: Fs1rState,
    pub last_patch_rev: u64,
    last_engine_rev: u64,
    /// In a mutex only because the editor has to be `Sync`.
    bench: Mutex<Option<Workbench>>,
    /// The names in the loaded EPROM.
    pub catalog: Option<Arc<EpromCatalog>>,
    pub file: Option<OpenFile>,
    pub undo_stack: VecDeque<Fs1rState>,
    pub active_part: usize,
    pub active_op: usize,
    pub active_unv: usize,
    pub active_ctrl: usize,
    pub all_params: page_all::AllParams,
    pub edit_all_ops: bool,
    pub igfx: IgfxUiState,
    pub prog_source: usize,
    pub prog_search: String,
    pub rename_buf: String,
    pub selected_prog: usize,
    pub settings: UserSettings,
    /// A window scale the user settled on and the host has been asked for, kept for new instances
    /// once the window has it (see [`scale::applied`]).
    pub settled_scale: Option<f32>,
    pub status_msg: Option<String>,
    pub telemetry: Telemetry,
    pub rt_display: f32,
    pub last_rt_update: Instant,
    pub eprom_rx: Mutex<mpsc::Receiver<Picked>>,
    pub eprom_tx: mpsc::Sender<Picked>,
    pub syx_in_rx: Mutex<mpsc::Receiver<Picked>>,
    pub syx_in_tx: mpsc::Sender<Picked>,
    pub syx_out_rx: Mutex<mpsc::Receiver<Picked>>,
    pub syx_out_tx: mpsc::Sender<Picked>,
}

impl EditorUi {
    #[must_use]
    pub fn new(shared: Arc<Shared>, params: Arc<EightParams>) -> Self {
        let settings = os_files::load_settings();
        let mut bg3d = Bg3d::new();
        bg3d.set_visible(settings.bg3d_enabled);
        let patch = shared.snapshot_patch();
        let rename_buf = patch.perf_name();
        let last_patch_rev = shared.patch_rev.load(Ordering::Acquire);
        let last_engine_rev = shared.engine_dump.rev();
        let telemetry = shared.telemetry.lock().map(|g| *g).unwrap_or_default();
        let (eprom_tx, eprom_rx) = mpsc::channel();
        let (syx_in_tx, syx_in_rx) = mpsc::channel();
        let (syx_out_tx, syx_out_rx) = mpsc::channel();

        Self {
            shared,
            params,
            bg3d,
            analyzer: analyzer::AnalyzerState::new(),
            page: 0,
            reference: patch.clone(),
            patch,
            last_patch_rev,
            last_engine_rev,
            bench: Mutex::new(None),
            catalog: None,
            file: None,
            undo_stack: VecDeque::with_capacity(32),
            active_part: 0,
            active_op: 0,
            active_unv: 0,
            active_ctrl: 0,
            all_params: page_all::AllParams::default(),
            edit_all_ops: false,
            igfx: IgfxUiState::new(crate::igfx::load_model()),
            prog_source: 0,
            prog_search: String::new(),
            rename_buf,
            selected_prog: 0,
            settings,
            settled_scale: None,
            status_msg: None,
            telemetry,
            rt_display: 18.0,
            last_rt_update: Instant::now()
                .checked_sub(Duration::from_secs(1))
                .unwrap_or_else(Instant::now),
            eprom_rx: Mutex::new(eprom_rx),
            eprom_tx,
            syx_in_rx: Mutex::new(syx_in_rx),
            syx_in_tx,
            syx_out_rx: Mutex::new(syx_out_rx),
            syx_out_tx,
        }
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.len() >= 32 {
            self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(self.patch.clone());
    }

    pub fn undo(&mut self) {
        if let Some(prev) = self.undo_stack.pop_back() {
            self.patch = prev;
            self.rename_buf = self.patch.perf_name();
            self.persist_and_push_full();
        }
    }

    /// Generates a new IGFX preset on the UI thread, blends it according to `amount` and `scope`,
    /// pushes the prior patch onto `undo_stack`, and dispatches the updated state to FSVR.
    pub fn apply_igfx(&mut self) {
        if self.igfx.amount <= 0.0 {
            return;
        }
        self.push_undo();
        let scope = self.igfx.scope as u8;
        let changed = crate::igfx::apply_igfx_to_patch_stratified(
            &self.igfx.model,
            &mut self.patch,
            self.active_part,
            self.igfx.category,
            self.igfx.amount,
            scope,
            &mut self.igfx.deck,
            &mut self.igfx.rng,
        );
        if !changed {
            return;
        }
        self.audition_low(self.igfx.category == crate::igfx::IgfxCategory::Bass);
        self.persist_and_push_full();
    }

    fn audition_low(&self, low: bool) {
        self.shared.audition_low.store(low, Ordering::Relaxed);
    }

    pub fn persist_patch(&self) {
        self.params.store_patch(&self.patch);
    }

    pub fn persist_and_push_full(&mut self) {
        self.params.store_patch(&self.patch);
        self.shared.push_state(&self.patch);
    }

    pub fn send_sysex_and_persist(&self, syx: &[u8]) {
        self.shared.send_sysex(syx);
        self.persist_patch();
    }

    /// Make `patch` the current one, and the one REVERT and the knobs' reset go back to.
    fn take_loaded(&mut self, patch: Fs1rState) {
        self.push_undo();
        self.audition_low(false);
        if let Some(file) = &mut self.file {
            file.loaded = None;
        }
        self.patch = patch;
        self.reference = self.patch.clone();
        self.rename_buf = self.patch.perf_name();
        self.persist_and_push_full();
    }

    fn bench(&mut self) -> &mut Workbench {
        let bench = self.bench.get_mut().unwrap_or_else(PoisonError::into_inner);
        bench.get_or_insert_with(|| {
            let mut bench = Workbench::new();
            if let Some(path) = &self.settings.eprom_path {
                bench.load_rom(path);
            }
            bench
        })
    }

    pub fn load_template(&mut self, idx: usize) {
        self.selected_prog = idx % Fs1rState::INIT_TEMPLATE_COUNT;
        // A patch has no system settings, so they stay as they are.
        self.take_loaded(Fs1rState {
            sys: self.patch.sys,
            ..Fs1rState::init_template(idx)
        });
    }

    pub fn load_rom_performance(&mut self, index: usize) {
        let mut patch = self.patch.clone();
        if self.bench().rom_performance(&mut patch, index) {
            self.selected_prog = index;
            self.take_loaded(patch);
        }
    }

    /// Load an EPROM voice into the active part.
    pub fn load_rom_voice(&mut self, index: usize) -> bool {
        let part = self.active_part;
        let mut patch = self.patch.clone();
        let ok = self.bench().rom_voice(&mut patch, part, index);
        if ok {
            self.take_loaded(patch);
        }
        ok
    }

    pub fn load_rom_fseq(&mut self, number: usize) {
        let mut patch = self.patch.clone();
        if self.bench().rom_fseq(&mut patch, number) {
            self.take_loaded(patch);
        }
    }

    /// Change the preset Fseq as an edit: held notes go on, and REVERT brings the old one back.
    pub fn pick_rom_fseq(&mut self, number: usize) {
        let mut patch = self.patch.clone();
        if !self.bench().rom_fseq(&mut patch, number) {
            return;
        }
        self.patch = patch;
        for idx in [0x15, 0x16, 0x17] {
            let value = self.patch.perf_c(idx);
            let syx = self.patch.set_perf_c(idx, value);
            self.shared.send_sysex(&syx);
        }
        self.persist_patch();
    }

    /// Change an effect type. The engine sets the new type's parameters to its defaults, so the
    /// patch takes those over too.
    pub fn set_fx_type(&mut self, idx: usize, value: u8) {
        let mut patch = self.patch.clone();
        let syx = patch.clone().set_perf_fx(idx, value);
        self.bench().param(&mut patch, &syx);
        self.patch = patch;
        self.send_sysex_and_persist(&syx);
    }

    /// Change a parameter that makes the engine load something, and take that over into the patch.
    pub fn change_and_load(&mut self, param: &Param, at: Target, value: u16) -> [u8; 10] {
        let mut patch = self.patch.clone();
        let syx = patch.set_param(param, at, value);
        self.bench().param(&mut patch, &syx);
        self.patch = patch;
        syx
    }

    /// Rename the performance and the active part's voice, without cutting held notes.
    pub fn rename(&mut self) {
        let old = self.patch.clone();
        let part = self.active_part;
        self.patch.set_perf_name(&self.rename_buf);
        self.patch.set_voice_name(part, &self.rename_buf);
        for i in 0..12 {
            let c = self.patch.perf_c(i);
            if c != old.perf_c(i) {
                let syx = self.patch.set_perf_c(i, c);
                self.shared.send_sysex(&syx);
            }
        }
        for i in 0..10 {
            let c = self.patch.voice(part, i);
            if c != old.voice(part, i) {
                let syx = self.patch.set_voice(part, i, c);
                self.shared.send_sysex(&syx);
            }
        }
        self.persist_patch();
    }

    pub fn set_fx_bypass(&self, setter: Option<&ParamSetter<'_>>, bypass: bool) {
        if let Some(s) = setter {
            s.begin_set_parameter(&self.params.fx_bypass);
            s.set_parameter(&self.params.fx_bypass, bypass);
            s.end_set_parameter(&self.params.fx_bypass);
        }
        self.shared.push_cmd(EngineCmd::SetFxBypass(bypass));
    }

    /// Load an EPROM image into a new device, off the audio thread, and have the engine take it.
    pub fn load_eprom(&mut self, path: PathBuf) {
        let Some(dev) = workbench::device_with_rom(
            &path,
            &self.settings,
            &self.patch,
            self.shared.fx_bypass.load(Ordering::Relaxed),
            f64::from(self.shared.analyzer.sample_rate()),
        ) else {
            self.status_msg = Some(format!("CAN'T READ {}", path.display()));
            return;
        };
        self.catalog = EpromCatalog::from_file(&path).map(Arc::new);
        self.settings.eprom_path = Some(path);
        os_files::save_settings(&self.settings);
        self.bench = Mutex::new(None);
        self.shared.rom_loaded.store(true, Ordering::Relaxed);
        self.shared.push_cmd(EngineCmd::SwapDevice(dev));
        self.status_msg = Some("EPROM LOADED".to_owned());
    }

    #[must_use]
    pub fn rom_status(&self) -> &'static str {
        if self.shared.rom_loaded.load(Ordering::Relaxed) {
            "EPROM LOADED · 384 PERF · 1408 VOICES · 90 FSEQ"
        } else if self.settings.eprom_path.is_some() {
            "CAN'T READ THIS EPROM FILE"
        } else {
            "NO EPROM LOADED (ALGORITHMIC INIT MODE)"
        }
    }

    /// Open a `.syx` file and load its first patch. A file with more of them comes up as a list in
    /// PROGRAMS.
    pub fn import_syx(&mut self, name: &str, data: &[u8]) {
        let patches = PatchFile::read(data);
        let count = patches.entries.len();
        let file = OpenFile {
            name: name.to_owned(),
            patches,
            loaded: None,
        };
        let before = self.file.replace(file);
        if count == 0 || !self.load_file_entry(0) {
            self.file = before;
            self.status_msg = Some(format!("NO FS1R OR DX7 PATCH IN {name}"));
            return;
        }
        if count > 1 {
            self.page = Page::Programs as usize;
            self.prog_source = page_programs::FILE_SOURCE;
            self.prog_search.clear();
        }
    }

    /// Load a patch of the open `.syx` file, a voice into the active part.
    pub fn load_file_entry(&mut self, index: usize) -> bool {
        let Some(file) = self.file.take() else {
            return false;
        };
        let part = self.active_part;
        let mut patch = self.patch.clone();
        let entry = file.patches.entries.get(index).copied();
        let done = entry.and_then(|e| self.bench().file_entry(&mut patch, &file.patches, e, part));
        if let (Some(entry), Some(done)) = (entry, done) {
            self.take_loaded(patch);
            let name = &file.patches.item(entry).name;
            let bank = &file.name;
            let place = match (file.patches.entries.len(), file.loaded) {
                (1, _) => format!("LOADED {name} FROM {bank}"),
                // "1 OF 256" would read as if the other 255 hadn't loaded.
                (count, None) => format!(
                    "ALL {count} PATCHES OF {bank} ARE LISTED · CLICK ONE TO LOAD IT · NOW: {name}"
                ),
                (count, Some(_)) => {
                    format!("LOADED {name} · PATCH {} OF {count} IN {bank}", index + 1)
                }
            };
            self.status_msg = Some(if done.incomplete {
                format!("{place} · SOME OF ITS VOICES OR ITS FSEQ ARE MISSING")
            } else {
                place
            });
            self.file = Some(OpenFile {
                loaded: Some(index),
                ..file
            });
            return true;
        }
        self.status_msg = Some(format!("CAN'T LOAD PATCH {} OF {}", index + 1, file.name));
        self.file = Some(file);
        false
    }

    pub fn poll_background(&mut self) {
        // A patch that didn't come from this editor: a project load, or a MIDI program change
        let rev = self.shared.patch_rev.load(Ordering::Acquire);
        let engine_rev = self.shared.engine_dump.rev();
        let outside = if engine_rev != self.last_engine_rev {
            self.params.load_patch()
        } else if rev != self.last_patch_rev {
            Some(self.shared.snapshot_patch())
        } else {
            None
        };
        self.last_patch_rev = rev;
        self.last_engine_rev = engine_rev;
        if let Some(patch) = outside
            && patch != self.patch
        {
            self.patch = patch;
            self.reference = self.patch.clone();
            self.rename_buf = self.patch.perf_name();
        }
        if self.catalog.is_none()
            && self.shared.rom_loaded.load(Ordering::Relaxed)
            && let Some(path) = &self.settings.eprom_path
        {
            // An empty catalog, if the file is gone by now, so this runs once.
            self.catalog = Some(Arc::new(EpromCatalog::from_file(path).unwrap_or_default()));
        }

        // Pull live telemetry
        if let Ok(t) = self.shared.telemetry.try_lock() {
            self.telemetry = *t;
        }
        self.shared
            .inspect_part
            .store(self.active_part as i32, Ordering::Relaxed);
        self.shared
            .inspect_op
            .store(self.active_op as i32, Ordering::Relaxed);

        let peak = self
            .telemetry
            .part_peaks
            .iter()
            .copied()
            .fold(0.0f32, f32::max);
        self.bg3d.set_audio_energy(peak);

        // Debounced × RT readout (500 ms)
        if self.last_rt_update.elapsed() >= Duration::from_millis(500) {
            let m = self.shared.realtime_x_milli.load(Ordering::Relaxed);
            if m > 0 {
                self.rt_display = (m as f32) / 1000.0;
            }
            self.last_rt_update = Instant::now();
        }

        // Async EPROM picker result
        let eprom_paths: Vec<Picked> = self
            .eprom_rx
            .lock()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for path in eprom_paths {
            match os_files::resolve_eprom_path(&path) {
                Ok(resolved) => self.load_eprom(resolved),
                Err(e) => {
                    self.status_msg = Some(e);
                }
            }
        }

        // Async SysEx import result
        let syx_in_paths: Vec<Picked> = self
            .syx_in_rx
            .lock()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for path in syx_in_paths {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.import_syx(&name, &bytes);
                }
                Err(e) => {
                    self.status_msg = Some(format!("READ ERROR: {e}"));
                }
            }
        }

        // Async SysEx export result
        let syx_out_paths: Vec<Picked> = self
            .syx_out_rx
            .lock()
            .map(|rx| rx.try_iter().collect())
            .unwrap_or_default();
        for path in syx_out_paths {
            let bytes = self.patch.to_sysex_stream();
            match std::fs::write(&path, &bytes) {
                Ok(()) => {
                    self.status_msg = Some(format!("SAVED {} BYTES", bytes.len()));
                }
                Err(e) => {
                    self.status_msg = Some(format!("SAVE ERROR: {e}"));
                }
            }
        }
    }

    /// Import the files dropped on the window, each by its extension.
    fn take_dropped_files(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for path in dropped.iter().map(|file| file.path().to_path_buf()) {
            let tx = match path.extension().and_then(|ext| ext.to_str()) {
                Some(ext) if ext.eq_ignore_ascii_case("syx") => &self.syx_in_tx,
                Some(ext)
                    if ["bin", "rom", "zip"]
                        .iter()
                        .any(|e| ext.eq_ignore_ascii_case(e)) =>
                {
                    &self.eprom_tx
                }
                _ => {
                    self.status_msg = Some("DROP A .SYX, .BIN, .ROM OR .ZIP FILE".to_owned());
                    continue;
                }
            };
            let _ = tx.send(path);
        }
    }

    /// Render one full `1280 × 960` logical frame inside `CentralPanel`.
    pub fn show(&mut self, root: &mut Ui, setter: Option<&ParamSetter<'_>>) {
        let ctx = &root.ctx().clone();
        // Notes, file dialogs and the host change what is shown, and none of them asks for a frame.
        ctx.request_repaint_after(AT_REST);
        self.take_dropped_files(ctx);
        self.poll_background();
        // The host may take a few frames to answer a request, or refuse it.
        if let Some(scale) = self.settled_scale
            && scale::applied(scale, self.params.editor_state.size())
        {
            self.settled_scale = None;
            self.settings.ui_scale = scale;
            os_files::save_settings(&self.settings);
        }

        if self.page == Page::Analyzer as usize {
            self.analyzer.update_from_ring(&self.shared.analyzer);
            if !self.analyzer.frozen {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
        } else if (self.page == Page::Ops as usize || self.page == Page::Formant as usize)
            && (self.shared.active_voices.load(Ordering::Relaxed) > 0
                || self.shared.auditioning.load(Ordering::Relaxed))
        {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(crate::params::fs1r_skin().ground))
            .show(root, |outer_ui| {
                // Pin everything to the fixed 1280 × 960 design grid from (0, 0), matching
                // `zerosize-audio/bluebox`, so host window transitions never skew layout.
                let design =
                    Rect::from_min_size(Pos2::ZERO, vec2(metrics::CANVAS_W, metrics::CANVAS_H));
                let mut ui = outer_ui.new_child(UiBuilder::new().max_rect(design));
                let ui = &mut ui;
                let plate = zerosize_ui::faceplate_with(ui, self.page, &mut [&mut self.bg3d]);
                let screen = design;

                // ---- Top Header (60 px) ----
                let voices = self.shared.active_voices.load(Ordering::Relaxed);
                let rom_ok = self.shared.rom_loaded.load(Ordering::Relaxed);
                let status_line = format!(
                    "FSVR · {:.1}× RT{}",
                    self.rt_display,
                    if rom_ok { " · EPROM" } else { "" }
                );
                let prog_code = format!("P{:02}", self.selected_prog + 1);
                let voices_txt = format!("{voices:02}");
                let mut fx_on = !self.shared.fx_bypass.load(Ordering::Relaxed);
                let mut audition = self.shared.auditioning.load(Ordering::Relaxed);
                let mut clicked_init = false;
                let mut clicked_panic = false;
                let prev_fx = fx_on;
                let prev_aud = audition;

                at(ui, metrics::header_rect(screen), |ui| {
                    // XMOD's readouts need the room.
                    let on_xmod = self.page == Page::Xmod as usize;
                    let status = if on_xmod { "" } else { &status_line };
                    Header::new("EIGHT-RS").status(status).show(
                        ui,
                        |ui| {
                            if on_xmod {
                                return self.params.xmod.readouts(ui);
                            }
                            ui.add(Readout::new("PROG", &prog_code));
                            ui.add(Readout::new("VOICES", &voices_txt).accent(voices > 0));
                        },
                        |ui| {
                            let help = Button::new("?").width(metrics::BUTTON_H);
                            if ui.add(help).clicked() {
                                let guide = egui::OpenUrl::new_tab(guide(self.page));
                                ui.ctx().open_url(guide);
                            }
                            if on_xmod {
                                return self.params.xmod.tools(ui);
                            }
                            if ui.add(Button::new("PANIC")).clicked() {
                                clicked_panic = true;
                            }
                            ui.add(Capsule::new(&mut fx_on, "FX RACK"));
                            ui.add(Capsule::new(&mut audition, "AUDITION"));
                            if ui.add(Button::new("INIT")).clicked() {
                                clicked_init = true;
                            }
                        },
                    );
                });

                if clicked_panic {
                    self.shared.push_cmd(EngineCmd::AllNotesOff);
                }
                if clicked_init {
                    self.load_template(0);
                }
                if fx_on != prev_fx {
                    self.set_fx_bypass(setter, !fx_on);
                }
                if audition != prev_aud {
                    self.shared.push_cmd(EngineCmd::Audition(audition));
                }

                // ---- Active Page Content ----
                let content = metrics::content_rect(screen);
                match Page::from_index(self.page) {
                    Page::Home => page_home::show(self, ui, content, setter),
                    Page::Programs => page_programs::show(self, ui, content),
                    Page::Parts => page_parts::show(self, ui, content),
                    Page::Ops => page_ops::show(self, ui, content),
                    Page::Formant => page_formant::show(self, ui, content),
                    Page::Filter => page_filter::show(self, ui, content),
                    Page::Fx => page_fx::show(self, ui, content, setter),
                    Page::Xmod => self.show_xmod(ui, content),
                    Page::AllParams => page_all::show(self, ui, content),
                    Page::Analyzer => {
                        self.analyzer.show(ui, plate, &self.shared.analyzer);
                    }
                    Page::Setup => page_setup::show(self, ui, content),
                }

                // ---- Bottom Tab Bar (80 px) ----
                at(ui, metrics::tabbar_rect(screen), |ui| {
                    ui.add(TabBar::new(&mut self.page, &TAB_NAMES).spread(Spread::Edges));
                });

                // ---- Bottom-Right Aspect-Locked Resize Grip ----
                if let Some(settled) = scale::grip(ui, &self.params.editor_state) {
                    self.settled_scale = Some(settled);
                }
            });
    }

    /// Modulation between this synth and all others on this computer.
    fn show_xmod(&self, ui: &mut Ui, rect: Rect) {
        if !self.params.xmod.show(ui, rect) {
            at(ui, rect, |ui| {
                zerosize_ui::body(ui, "XMOD starts when the host starts the synth.");
            });
        }
    }
}

/// Place a scoped child UI at an exact `Rect` on the fixed `1280 × 960` canvas.
pub fn at(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(rect), add);
}

/// Consistent plugin knob style (`KnobStyle::Arc` — crisp arc always visible against FS1R blue).
pub const PLUGIN_KNOB_STYLE: KnobStyle = KnobStyle::Arc;

/// Visual and value-range specification for [`byte_knob`].
pub struct KnobSpec<'a> {
    pub min: i32,
    pub max: i32,
    pub size: KnobSize,
    pub label: &'a str,
    pub signed: bool,
    pub fmt: Option<&'a dyn Fn(i32) -> String>,
}

/// Helper: render a `zerosize_ui::Knob` wired to a raw `u8` byte parameter with `.stored()` reset.
pub fn byte_knob(
    ui: &mut Ui,
    val: &mut u8,
    stored: u8,
    spec: &KnobSpec<'_>,
    salt: impl egui::AsIdSalt,
) -> bool {
    let mut v = i32::from(*val).clamp(spec.min, spec.max);
    let st = i32::from(stored).clamp(spec.min, spec.max);
    let mut k = Knob::new(&mut v, spec.min..=spec.max)
        .size(spec.size)
        .style(PLUGIN_KNOB_STYLE)
        .label(spec.label)
        .stored(st)
        .default(st)
        .signed(spec.signed)
        .id_salt(salt);
    if let Some(f) = spec.fmt {
        k = k.format(f);
    }
    let resp = ui.add(k);
    if resp.changed() {
        *val = v.clamp(spec.min, spec.max) as u8;
        true
    } else {
        false
    }
}

/// A choice from a list: a caption over a box with the chosen name. A click on the box opens all names
/// in the kit's [`PopupList`], and a click on one of them chooses it.
///
/// The wheel steps through the names, a double-click takes a typed name or number, and Alt-click or a
/// right-click goes back to `stored`. `id_salt` has to be unique in the editor.
pub fn dropdown(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    caption: &str,
    val: &mut usize,
    stored: usize,
    names: &[&str],
    width: f32,
) -> bool {
    let last = names.len().saturating_sub(1);
    let (now, stored) = ((*val).min(last), stored.min(last));
    let name = names.get(now).copied().unwrap_or_default();
    let id = egui::Id::unique("dropdown").with(id_salt);

    let (rect, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());
    let field = Rect::from_min_max(Pos2::new(rect.left(), rect.top() + 18.0), rect.max);
    let resp = ui
        .interact(field, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let alt = ui.input(|i| i.modifiers.alt);
    let was_open = PopupList::is_open(ui.ctx(), id);
    let mut open = was_open;
    let mut next = now;

    if resp.secondary_clicked() || resp.clicked() && alt {
        next = stored;
        open = false;
    } else if resp.double_clicked() {
        // The first of the two clicks opened the list; the typed name takes its place.
        entry::open(ui.ctx(), id, name.to_owned());
        open = false;
    } else if resp.clicked() {
        open = !open;
    } else if resp.hovered() && !open {
        // One notch is one name, and nothing around the box scrolls with it.
        let wheel = wheel_delta(ui);
        if wheel > 0.5 {
            next = (now + 1).min(last);
        } else if wheel < -0.5 {
            next = now.saturating_sub(1);
        }
    }

    paint_dropdown(ui, rect, field, &resp, open, caption, name, now != stored);

    let numbered = |i: i32| {
        let i = i.max(0) as usize;
        format!("{:02} {}", i + 1, names.get(i).copied().unwrap_or_default())
    };
    if let Some(typed) = entry::show(ui, id, field, &|text| {
        value_entry::read_with_units(text, 0, last as i32, &numbered)
    }) {
        next = typed.max(0) as usize;
    }
    if open {
        let popup = PopupList::new(id, names)
            .current(Some(now))
            .style(Type::BUTTON.sized(12.0))
            .show(ui, field);
        next = popup.picked.unwrap_or(next);
        open = !popup.close;
    }
    if open != was_open {
        PopupList::set_open(ui.ctx(), id, open);
    }

    let changed = next != now;
    if changed {
        *val = next;
    }
    changed
}

/// How far the wheel turned this frame, in points (up is positive), kept from any parent that
/// would scroll by it. As the kit's own controls read it: egui only offers the wheel smoothed over
/// several frames, which would count one notch many times, so this reads the events themselves.
fn wheel_delta(ui: &Ui) -> f32 {
    let options = ui.ctx().options(|o| o.input_options);
    ui.input_mut(|i| {
        i.smooth_scroll_delta.y = 0.0;
        let page = i.viewport_rect().height();
        i.events
            .iter()
            .filter_map(|event| match event {
                // Shift turns the wheel sideways, as it does in egui.
                egui::Event::MouseWheel {
                    unit,
                    delta,
                    phase: egui::TouchPhase::Move,
                    modifiers,
                    ..
                } if !modifiers.matches_any(options.horizontal_scroll_modifier) => {
                    Some(match unit {
                        egui::MouseWheelUnit::Point => delta.y,
                        egui::MouseWheelUnit::Line => delta.y * options.line_scroll_speed,
                        egui::MouseWheelUnit::Page => delta.y * page,
                    })
                }
                _ => None,
            })
            .sum()
    })
}

/// The caption and the box of a [`dropdown`], drawn like the box beside **TYPE** on the HOME page.
#[expect(clippy::too_many_arguments, reason = "one caller, one drawing")]
fn paint_dropdown(
    ui: &Ui,
    rect: Rect,
    field: Rect,
    resp: &Response,
    open: bool,
    caption: &str,
    name: &str,
    modified: bool,
) {
    /// Puts the name over the names in the list.
    const INSET: f32 = 10.0;
    let skin = Skin::current(ui.ctx());
    let painter = ui.painter();
    paint_tracked(
        painter,
        Pos2::new(rect.left(), rect.top() + 7.0),
        Align2::LEFT_CENTER,
        caption,
        Type::CAPTION,
        skin.ink_2(),
    );
    let radius = CornerRadius::same(metrics::RADIUS_MD);
    if open || resp.is_pointer_button_down_on() {
        painter.rect_filled(field, radius, skin.press());
    }
    let border = if open || resp.hovered() {
        skin.ink
    } else {
        skin.line_hi()
    };
    painter.rect_stroke(
        field,
        radius,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );
    let y = field.center().y;
    paint_tracked(
        painter,
        Pos2::new(field.left() + INSET, y),
        Align2::LEFT_CENTER,
        name,
        Type::BUTTON.sized(12.0),
        if modified { skin.accent } else { skin.ink },
    );
    let arrow = if open { Icon::Up } else { Icon::Down };
    let x = field.right() - INSET - Icon::SIZE / 2.0;
    arrow.paint(painter, Pos2::new(x, y), skin.ink_2());
}

/// Snapshot helper used by `examples/screenshots.rs` to drive real OpenGL 3.2 Core renders of every tab.
pub mod snapshot {
    use std::sync::Arc;

    use egui;

    use super::{EditorUi, Page};
    use crate::engine::Shared;
    use crate::params::EightParams;

    pub struct SnapshotGui {
        pub editor: EditorUi,
    }

    impl SnapshotGui {
        #[must_use]
        pub fn new(shared: Arc<Shared>, params: Arc<EightParams>) -> Self {
            Self {
                editor: EditorUi::new(shared, params),
            }
        }

        pub fn set_page(&mut self, page: Page) {
            self.editor.page = page as usize;
            self.editor
                .bg3d
                .set_view(crate::bg3d::BgView::from_page(page as usize));
            // Settle camera immediately for crisp static screenshots
            for _ in 0..80 {
                self.editor.bg3d.step(0.03);
            }
        }

        pub fn show(&mut self, ui: &mut egui::Ui) {
            self.editor.show(ui, None);
        }
    }
}

/// Helper to render a DAW-bound `IntParam` as a `zerosize_ui::Knob`. The engine gets the value from
/// the parameter.
pub fn daw_knob(
    ui: &mut Ui,
    param: &nice_plug::prelude::IntParam,
    setter: Option<&ParamSetter<'_>>,
    slot: &str,
    label: &str,
    size: KnobSize,
) {
    let mut v = param.value();
    let resp = ui.add(
        Knob::new(&mut v, 0..=127)
            .size(size)
            .style(PLUGIN_KNOB_STYLE)
            .slot(slot)
            .label(label)
            .stored(64)
            .default(64)
            .signed(true)
            .format(&|x| format!("{:+}", x - 64))
            .id_salt(slot),
    );
    if let Some(s) = setter {
        if resp.drag_started() {
            s.begin_set_parameter(param);
        }
        if resp.changed() {
            if !resp.dragged() {
                s.begin_set_parameter(param);
            }
            s.set_parameter(param, v);
            if !resp.dragged() {
                s.end_set_parameter(param);
            }
        }
        if resp.drag_stopped() {
            s.end_set_parameter(param);
        }
    }
}
