// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! XMOD: modulation between all synths that run on this computer.
//!
//! [`Patched`] tells the others what there is to connect, and brings their signals to the engine.
//! [`Seat`] is the synth's place in the studio: it is saved with the project and has the page.
//! [`Renderer`] is what the audio thread has of it.
//!
//! Nothing here writes to the patch.

mod ports;

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use eight_core::{ENGINE_SAMPLE_RATE, FEED_FRAMES, FsvrDevice, Modulation};
use nih_plug::params::persist::PersistentField;
use nih_plug::prelude::{Transport, nih_log};
use nih_plug_egui::egui::{Rect, Ui};
use zerosize_xmod::{
    Clock, DestInfo, Engine, Format, ModBlock, Modulate, Note, Panel, Ports, Share, SourceInfo,
    Studio, SynthInfo, Wait,
};
use zerosize_xmod_ui::Xmod;

use ports::{DESTS, SOURCES, Socket};
pub use ports::{Dest, Source};

const INFO: SynthInfo = SynthInfo {
    name: "EIGHT-RS",
    version: env!("CARGO_PKG_VERSION"),
};

/// The engine with the signals that go to and come from other synths.
pub struct Patched {
    device: FsvrDevice,
    /// What the others hear, by source.
    taps: Vec<Vec<f32>>,
}

impl Deref for Patched {
    type Target = FsvrDevice;

    fn deref(&self) -> &FsvrDevice {
        &self.device
    }
}

impl DerefMut for Patched {
    fn deref_mut(&mut self) -> &mut FsvrDevice {
        &mut self.device
    }
}

impl From<FsvrDevice> for Patched {
    fn from(device: FsvrDevice) -> Self {
        Self {
            device,
            taps: vec![Vec::new(); Source::ALL.len()],
        }
    }
}

impl Patched {
    /// Makes room for blocks of this length. Allocates.
    fn prepare(&mut self, frames: usize) {
        for buffer in &mut self.taps {
            buffer.resize(frames.max(buffer.len()), 0.0);
        }
    }
}

impl Modulate for Patched {
    type Source = Source;
    type Dest = Dest;

    fn source(source: Source) -> Share<SourceInfo> {
        Share::Shared(SOURCES[source.index()].info)
    }

    fn dest(dest: Dest) -> Share<DestInfo> {
        DESTS[dest.index()].share
    }

    fn inventory(&self) -> Vec<String> {
        ports::inventory()
    }

    fn render(&mut self, block: &mut ModBlock<'_, Self>, [left, right]: [&mut [f32]; 2]) {
        let frames = block.frames();
        let mut modulation = Modulation::new(frames);
        let types = self.device.effect_types();
        for (dest, port) in Dest::ALL.iter().zip(&*DESTS) {
            let Some(offsets) = block.audio(*dest, None) else {
                continue;
            };
            match port.socket {
                Socket::Input(input, part) => modulation.send(input, part, offsets),
                Socket::Param { param, part, op } => {
                    // An effect type uses only some of the parameters.
                    if let Some(view) = param.view_under(types) {
                        modulation.shift(param, &view, part, op, offsets);
                    }
                }
                Socket::None => {}
            }
        }
        for ((source, port), tap) in Source::ALL.iter().zip(&*SOURCES).zip(&mut self.taps) {
            if block.wanted(*source) {
                tap[..frames].fill(0.0);
                modulation.listen(port.output, tap);
            }
        }
        self.device.render([left, right], &mut modulation);
        for (source, tap) in Source::ALL.iter().zip(&self.taps) {
            if block.wanted(*source) {
                // The voices are already one signal, so there is no voice to name.
                block.tap(*source, None, 0, &tap[..frames]);
            }
        }
    }
}

/// Where the song is for what the synth plays at the start of the host's buffer, and the macros.
#[derive(Clone, Copy)]
pub struct Moment {
    clock: Clock,
    macros: [f32; 4],
}

impl Moment {
    #[must_use]
    pub fn new(transport: &Transport, wait: u32, macros: [f32; 4]) -> Self {
        let song = transport.pos_samples().filter(|_| transport.playing);
        let clock = Clock {
            song: song.map_or(0.0, |song| song as f64 - f64::from(wait)),
            playing: song.is_some(),
            tempo: transport.tempo.unwrap_or(120.0),
        };
        Self { clock, macros }
    }
}

impl Default for Moment {
    fn default() -> Self {
        let clock = Clock {
            song: 0.0,
            playing: false,
            tempo: 120.0,
        };
        Self {
            clock,
            macros: [0.0; 4],
        }
    }
}

/// Renders for the audio thread, connected once there is something to connect to.
pub struct Renderer {
    engine: Option<Box<Engine<Patched>>>,
    moment: Moment,
    /// Host samples since the moment.
    done: usize,
    /// Notes for the next block.
    notes: Vec<Note>,
}

/// More notes than this in one block are left out: they only matter to who follows them.
const MAX_NOTES: usize = 4 * 16 * 128;

impl Default for Renderer {
    fn default() -> Self {
        Self {
            engine: None,
            moment: Moment::default(),
            done: 0,
            notes: Vec::with_capacity(MAX_NOTES),
        }
    }
}

impl Renderer {
    /// Takes the synth's place in the studio. Allocates: not for the audio thread.
    ///
    /// Returns how long the plugin has to delay its input, so that its routes arrive on time.
    pub fn join(
        &mut self,
        synth: &mut Patched,
        seat: &Seat,
        studio: impl FnOnce() -> Studio,
        host_rate: f64,
        host_buffer: usize,
    ) -> Wait {
        let host_buffer = host_buffer.max(1);
        let format = Format {
            host_rate,
            engine_rate: ENGINE_SAMPLE_RATE,
            host_buffer,
            engine_buffer: host_buffer.max(FEED_FRAMES),
        };
        if let Some(engine) = seat.take_place(studio) {
            self.engine = Some(engine);
        }
        if let Some(engine) = &mut self.engine {
            engine.prepare(format);
        }
        synth.prepare(format.engine_buffer);
        self.notes.clear();
        let panel = seat.panel();
        panel.map(|panel| panel.wait(&format)).unwrap_or_default()
    }

    /// Whether the host bounces: then it waits for everybody.
    pub fn set_offline(&mut self, offline: bool) {
        if let Some(engine) = &mut self.engine {
            engine.set_offline(offline);
        }
    }

    /// The host's next buffer starts here.
    pub fn follow(&mut self, moment: Moment) {
        self.moment = moment;
        self.done = 0;
    }

    fn note(&mut self, note: Note) {
        if self.engine.is_some() && self.notes.len() < MAX_NOTES {
            self.notes.push(note);
        }
    }

    /// Notes a key for the next block.
    pub fn midi(&mut self, message: &[u8]) {
        let &[status, key, velocity] = message else {
            return;
        };
        let (frame, channel) = (0, status & 0x0F);
        match (status & 0xF0, velocity) {
            (0x90, 1..) => self.note(Note::On {
                frame,
                key,
                channel,
                velocity: f32::from(velocity) / 127.0,
            }),
            (0x80 | 0x90, _) => self.note(Note::Off {
                frame,
                key,
                channel,
            }),
            // All sound off, and all notes off
            (0xB0, _) if key == 120 || key >= 123 => self.release(channel),
            _ => {}
        }
    }

    fn release(&mut self, channel: u8) {
        for key in 0..128 {
            self.note(Note::Off {
                frame: 0,
                key,
                channel,
            });
        }
    }

    pub fn release_all(&mut self) {
        (0..16).for_each(|channel| self.release(channel));
    }

    /// Renders what the host gets.
    pub fn render(&mut self, synth: &mut Patched, [left, right]: [&mut [f32]; 2]) {
        let Some(engine) = &mut self.engine else {
            synth.process(left, right);
            return;
        };
        let Moment { clock, macros } = self.moment;
        let clock = |done: usize| {
            let passed = if clock.playing { done as f64 } else { 0.0 };
            Clock {
                song: clock.song + passed,
                ..clock
            }
        };
        if synth.is_native_rate() {
            let out = [&mut *left, &mut *right];
            engine.render(synth, clock(self.done), &self.notes, macros, out);
            self.notes.clear();
        } else {
            let mut done = 0;
            loop {
                done += synth.read(&mut left[done..], &mut right[done..]);
                if done == left.len() {
                    break;
                }
                let (mut l, mut r) = ([0.0; FEED_FRAMES], [0.0; FEED_FRAMES]);
                let now = clock(self.done + done);
                engine.render(synth, now, &self.notes, macros, [&mut l, &mut r]);
                self.notes.clear();
                synth.feed(&l, &r);
            }
        }
        self.done += left.len();
    }
}

/// The synth's place in the studio. It has none until the host prepares the plugin, so that a host
/// that only looks for plugins starts nothing.
#[derive(Clone, Default)]
pub struct Seat(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// The page, with the panel behind it.
    joined: Option<(Panel, Xmod)>,
    /// What the project says, until the synth takes its place.
    loaded: Option<String>,
}

impl Seat {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes the synth's place, or goes back to the one that a project remembers. Returns the engine
    /// if it is a new one.
    fn take_place(&self, studio: impl FnOnce() -> Studio) -> Option<Box<Engine<Patched>>> {
        let mut state = self.state();
        let loaded = state.loaded.take();
        let stays = state
            .joined
            .as_ref()
            .is_some_and(|(panel, _)| loaded.as_ref().is_none_or(|saved| panel.restore(saved)));
        if stays {
            return None;
        }
        // The old one leaves first: its id may be the one that the project remembers.
        state.joined = None;
        let (engine, panel) = studio().join::<Patched>(&INFO, loaded.as_deref());
        if let Some(problem) = panel.problem() {
            nih_log!("XMOD: {problem}");
        }
        state.joined = Some((panel.clone(), Xmod::new(panel)));
        Some(Box::new(engine))
    }

    /// The panel, once the synth has its place.
    #[must_use]
    pub fn panel(&self) -> Option<Panel> {
        self.state().joined.as_ref().map(|(panel, _)| panel.clone())
    }

    /// Draws the page. Returns whether there is one.
    pub fn show(&self, ui: &mut Ui, rect: Rect) -> bool {
        let mut state = self.state();
        let Some((_, page)) = &mut state.joined else {
            return false;
        };
        page.show(ui, rect);
        true
    }

    /// The page's readouts, for the header.
    pub fn readouts(&self, ui: &mut Ui) {
        if let Some((_, page)) = &self.state().joined {
            page.readouts(ui);
        }
    }

    /// The page's buttons, for the header.
    pub fn tools(&self, ui: &mut Ui) {
        if let Some((_, page)) = &self.state().joined {
            page.tools(ui);
        }
    }
}

/// The host saves the synth's id, name and routes with the project.
impl PersistentField<'_, String> for Seat {
    fn set(&self, saved: String) {
        self.state().loaded = Some(saved);
    }

    fn map<F, R>(&self, f: F) -> R
    where
        F: Fn(&String) -> R,
    {
        let state = self.state();
        // A state that the synth has not taken over yet is newer than what the synth has.
        let joined = || state.joined.as_ref().map(|(panel, _)| panel.save());
        f(&state.loaded.clone().or_else(joined).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests;
