// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! The audio thread's side of an edit must not allocate or free memory. This covers the Rust side:
//! the engine's C++ has an allocator of its own.

// Debug builds have nice-plug's own allocator, and there can be only one.
#![cfg(not(debug_assertions))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use eight_core::{Fs1rState, FsvrDevice};
use eight_plugin::engine::{Engine, EngineCmd, Shared};
use eight_plugin::xmod::Seat;
use zerosize_xmod::{Address, Studio};

thread_local!(static CALLS: Cell<usize> = const { Cell::new(0) });

struct Counting;

// SAFETY: Hands everything to the system allocator and only counts the calls.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.set(CALLS.get() + 1);
        // SAFETY: The caller keeps `alloc`'s contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        CALLS.set(CALLS.get() + 1);
        // SAFETY: `ptr` came from `System.alloc` above.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn edits_reach_the_engine_without_allocating() {
    let shared = Arc::new(Shared::new());
    let mut engine = Engine::new(Arc::clone(&shared));
    let (mut l, mut r) = ([0.0f32; 1024], [0.0f32; 1024]);
    for round in 0..4 {
        let mut patch = Fs1rState::init_template(round);
        shared.push_state(&patch);
        for value in 0..40 {
            shared.send_sysex(&patch.set_voice(0, 0x57, value));
        }
        shared.push_cmd(EngineCmd::SwapDevice(FsvrDevice::new()));
        shared.push_cmd(EngineCmd::SetDac(round % 2 == 0));

        let before = CALLS.get();
        engine.process_block(&mut l, &mut r);
        assert_eq!(CALLS.get(), before, "round {round}");
    }
}

#[test]
fn modulation_reaches_the_engine_without_allocating() {
    for rate in [44_100.0, 48_000.0] {
        let shared = Arc::new(Shared::new());
        let (mut engine, seat) = (Engine::new(Arc::clone(&shared)), Seat::default());
        engine.set_sample_rate(rate);
        engine.join(&seat, Studio::loopback, 1024);
        let panel = seat.panel().unwrap();
        let port = |port: &str| Address {
            instance: panel.id(),
            port: port.to_owned(),
        };
        for (from, to) in [
            ("op.1.v", "part.1.phase"),
            ("lfo1", "part.1.cutoff"),
            ("xmod.audio", "op.1.v.level"),
            ("part.1", "fx.rev.return"),
        ] {
            panel.connect(port(from), port(to), 0.5).unwrap();
        }
        let (mut l, mut r) = ([0.0f32; 1024], [0.0f32; 1024]);
        for round in 0..20 {
            panel.tick();
            let before = CALLS.get();
            engine.send_midi_direct(&[if round % 2 == 0 { 0x90 } else { 0x80 }, 60, 100]);
            engine.process_block(&mut l, &mut r);
            assert_eq!(CALLS.get(), before, "round {round} at {rate}");
        }
        engine.all_notes_off();
        assert_eq!(panel.status().len(), 4);
    }
}
