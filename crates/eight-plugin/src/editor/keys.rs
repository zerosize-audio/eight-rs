// SPDX-FileCopyrightText: 2026 Zerosize Audio
// SPDX-License-Identifier: GPL-3.0-only

//! Keys that a VST3 host such as REAPER keeps from the editor's window and passes on itself: Space,
//! Backspace, the arrows and the like. The editor takes them only while a text field is taking typing,
//! so that all others, such as Space for play, stay with the host.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use egui::{Context, Event, Key};
use nice_plug::editor::{Modifiers, VirtualKeyCode};

#[derive(Default)]
pub struct HostKeys {
    wanted: AtomicBool,
    waiting: Mutex<Vec<Event>>,
}

impl HostKeys {
    /// Whether a text field takes typing. Set at the end of each frame.
    pub fn set_wanted(&self, wanted: bool) {
        self.wanted.store(wanted, Ordering::Release);
        if !wanted {
            self.take_waiting();
        }
    }

    /// Takes a key for the next frame. `false` leaves it to the host.
    pub fn take(&self, key: VirtualKeyCode, pressed: bool, held: Modifiers) -> bool {
        let Some(key) = egui_key(key).filter(|_| self.wanted.load(Ordering::Acquire)) else {
            return false;
        };
        let modifiers = egui_modifiers(held);
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.push(Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
        if key == Key::Space && pressed && !modifiers.command && !modifiers.ctrl {
            waiting.push(Event::Text(" ".to_owned()));
        }
        true
    }

    /// Adds the keys to this frame's input. One that the window got as well is not added twice.
    pub fn deliver(&self, ctx: &Context) {
        let keys = self.take_waiting();
        if !keys.is_empty() {
            ctx.input_mut(|input| {
                let own = input.events.clone();
                input
                    .events
                    .extend(keys.into_iter().filter(|key| !own.contains(key)));
            });
        }
    }

    fn take_waiting(&self) -> Vec<Event> {
        std::mem::take(&mut *self.waiting.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

fn egui_modifiers(held: Modifiers) -> egui::Modifiers {
    let mac = cfg!(target_os = "macos");
    let command = held.contains(Modifiers::COMMAND);
    egui::Modifiers {
        alt: held.contains(Modifiers::ALT),
        shift: held.contains(Modifiers::SHIFT),
        ctrl: if mac {
            held.contains(Modifiers::CONTROL)
        } else {
            command
        },
        mac_cmd: mac && command,
        command,
    }
}

fn egui_key(key: VirtualKeyCode) -> Option<Key> {
    Some(match key {
        VirtualKeyCode::Backspace => Key::Backspace,
        VirtualKeyCode::Tab => Key::Tab,
        VirtualKeyCode::Return | VirtualKeyCode::NumpadEnter => Key::Enter,
        VirtualKeyCode::Escape => Key::Escape,
        VirtualKeyCode::Space => Key::Space,
        VirtualKeyCode::Home => Key::Home,
        VirtualKeyCode::End => Key::End,
        VirtualKeyCode::PageUp => Key::PageUp,
        VirtualKeyCode::PageDown => Key::PageDown,
        VirtualKeyCode::ArrowLeft => Key::ArrowLeft,
        VirtualKeyCode::ArrowUp => Key::ArrowUp,
        VirtualKeyCode::ArrowRight => Key::ArrowRight,
        VirtualKeyCode::ArrowDown => Key::ArrowDown,
        VirtualKeyCode::Insert => Key::Insert,
        VirtualKeyCode::Delete => Key::Delete,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers::empty();

    /// The events that a frame sees when its window got `own`.
    fn frame(keys: &HostKeys, own: Vec<Event>) -> Vec<Event> {
        let input = egui::RawInput {
            events: own,
            ..egui::RawInput::default()
        };
        let mut seen = vec![];
        Context::default()
            .run_ui(input, |ui| {
                keys.deliver(ui.ctx());
                seen = ui.input(|i| i.events.clone());
            })
            .drop_without_applying_deltas();
        seen
    }

    #[test]
    fn keys_stay_with_the_host_unless_a_text_field_takes_typing() {
        let keys = HostKeys::default();
        assert!(!keys.take(VirtualKeyCode::Space, true, NONE));
        keys.set_wanted(true);
        assert!(keys.take(VirtualKeyCode::Space, true, NONE));
        assert!(!keys.take(VirtualKeyCode::VolumeUp, true, NONE));
        keys.set_wanted(false);
        assert!(frame(&keys, vec![]).is_empty(), "the field was left");
    }

    #[test]
    fn a_key_reaches_the_frame_once() {
        let keys = HostKeys::default();
        keys.set_wanted(true);
        keys.take(VirtualKeyCode::Space, true, NONE);
        keys.take(VirtualKeyCode::Backspace, true, NONE);
        let space = Event::Text(" ".to_owned());
        let seen = frame(&keys, vec![space.clone()]);
        assert_eq!(seen.iter().filter(|e| **e == space).count(), 1);
        let back = |e: &Event| {
            matches!(
                e,
                Event::Key {
                    key: Key::Backspace,
                    pressed: true,
                    ..
                }
            )
        };
        assert!(seen.iter().any(back));
        assert_eq!(frame(&keys, vec![]), vec![]);
    }

    #[test]
    fn a_shortcut_types_nothing() {
        let keys = HostKeys::default();
        keys.set_wanted(true);
        keys.take(VirtualKeyCode::Space, true, Modifiers::COMMAND);
        let seen = frame(&keys, vec![]);
        assert!(!seen.iter().any(|e| matches!(e, Event::Text(_))));
    }
}
