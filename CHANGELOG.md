# Changelog

All notable changes to **eight-rs** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- A [user guide](https://zerosize-audio.github.io/eight-rs/) that explains every page and knob, with drawings you can play with. The **?** in the header opens it at the part about the page you are on.

## [0.1.5] - 2027-01-02

### Added

- **XMOD**, a page that lets the Zerosize synths on one computer modulate each other, across tracks. Operators, envelopes, LFOs and whole parts are sources; nearly every voice and part parameter is a destination. The routes are saved with the project.
- Four macro parameters for the host to automate, which every synth on the XMOD page can follow.

### Changed


- The header and the tab bar stand on bands of a slightly different colour, and the frame around the page is gone.
- Text is crisper, most visibly on 1x displays. The editor moved to egui 0.37 and the current Zerosize UI kit. Building from source now needs Rust 1.95.
- The plugin framework is nice-plug, the successor of nih-plug, and the window comes from baseview as the UI kit has it, which avoids a crash on macOS before 14. Projects, automation and saved window sizes carry over.
- File dialogs now come from the UI kit. On a Mac that is slow to show its file panel, the status line no longer says so or suggests dropping the file on the window.

### Fixed

- Dragging the resize grip lays out each frame for the window's new size, not the previous one.
- A drag of the resize grip goes on when the pointer leaves the window, and a button released outside ends it.
- A window scale the host refuses is no longer kept for new instances.
- On Linux, opening a text field no longer crashes the plugin, and it takes the keyboard.
- On Windows, a VST3 host that handles window messages while it takes a parameter change no longer crashes when the editor changes one.

## [0.1.4] - 2026-12-30

### Changed

- The LFO waves, the spectral form, the effect types and the controller destination are chosen from a list that opens on a click. Before, `<` and `>` stepped through them one by one. The wheel, a double-click to type and Alt-click to reset work as before, and a right-click resets too.

## [0.1.3] - 2026-12-30

### Added

- **TYPE** on **HOME** says what **RANDOM** should make: one of 16 kinds of sound, such as a bass, a pad or a kick. Click one in the list and it makes a sound of that kind. A bass sounds an octave under the key, and **AUDITION** plays it an octave lower. **SEQUENCE** makes tight sounds to play sequences with, without a rhythm of their own. **TYPE** starts on **SYNTH**.
- **ALL PARAMS** page: every parameter of the FS1R, system settings and controllers included, with a search field.
- **FX** shows all settings of the chosen reverb, variation and insertion effect, by name and in their units. The master EQ shows Hz and Q.
- An EPROM image or a `.syx` file can be dropped on the plugin window.

### Changed

- **RANDOM** makes a whole new sound with a small neural network inside the plugin. Before, it moved some 50 settings by chance. It now sets 712 parameters, among them velocity and key scaling, the noise operators, formant and FM control, and every setting of the effects. Each type has up to 128 starting sounds, varied every time, and none comes back before all have been played. The volume, pan and controllers stay as they are. A whole new sound, with **AMOUNT** at 100% and **SCOPE** on ALL, turns the other parts and the formant sequence off and opens the part's key and velocity range, on the performance's MIDI channel.
- **AMOUNT** starts at 100% instead of 30%. Lower values keep more of the current patch.
- After **IMPORT .SYX** of a bank, the status line says that all its patches are listed and that a click loads one. It said "1 OF 256", which read as if only the first one had loaded. An import on **SETUP** now goes to the list in **PROGRAMS**.

### Fixed

- The Init patches had their effects at the lowest settings, for example a 0.3 s hall and a delay without delay time. They now have the settings that the FS1R gives these effects.
- Edits reach the sound engine whatever the FS1R's device number is.
- On macOS, a file dialog that opened while the plugin drew a frame crashed the DAW. If macOS gives the plugin no dialog, another one comes up instead.

## [0.1.2] - 2026-12-28

### Added

- **SETUP → DAC EMULATION**, off by default: the frequency response of the FS1R's output stage, from the Sanyo LC78834M converter to the output socket. `docs/DAC.md` has the sources and what is left out.
- **IMPORT .SYX** opens whole banks. All patches in the file are listed in **PROGRAMS** under **.SYX FILE**, and a click loads one. Performances take their internal voices and formant sequences from the same file, and the status line says if some are missing.
- **IMPORT .SYX** also reads 32-voice DX7 banks, which it rejected before, and DX7II and TX802 performances. Files with a wrong checksum or a missing end byte load too.

### Changed

- An imported voice always goes into the active part, also if the file names another part. On part 1 it gives the performance its name, as an EPROM voice does.

## [0.1.1] - 2026-12-27

The first full release. The plugins sound and work the same as in the 0.1.0 pre-release.

## [0.1.0] - 2026-12-27

### Added

- Safe Rust FFI bridge (`eight-core`) wrapping the GPL-3.0 [FSVR](https://github.com/musicastudio/FSVR) Yamaha FS1R synthesis core (`vendor/FSVR` submodule), including upstream `selfTest` integration and typed FS1R SysEx bulk-dump / parameter-change encoders.
- Real 2 MB Yamaha FS1R v1.20 EPROM catalog reader (`EpromCatalog`) with automatic 16-bit byte-swap detection, parsing all 384 Performances, 1,408 Voices (256 Native + 1,152 DX7), and 90 Formant Sequences with real names and categories.
- Nine-page `zerosize-ui` editor (`HOME`, `PROGRAMS`, `PARTS`, `OPS`, `FORMANT`, `FILTER`, `FX`, `ANALYZER`, `SETUP`) in the FS1R steel-blue panel palette with WCAG-verified contrast, interactive 88-algorithm routing graph, live FSVR operator waveform & EQ plots, and a 4096-point FFT + triggered oscilloscope analyzer.
- Watertight parametric Yamaha FS1R 1U rack 3D CAD model (`cad/eight.sculta`) rendered as an OpenGL 3.2 Core architectural hidden-line backdrop (`bg3d.rs`).
- Whole-window HiDPI scaling (`50%`–`160%`) and aspect-locked resize-drag fixes across AUv2, CLAP, and VST3, plus macOS Audio Unit v2 packaging (`packaging/auv2` via `clap-wrapper` v0.18.0) verified with `auval -v aumu Fs1r ZszA`.
- Bring-Your-Own EPROM (`.bin`/`.rom`/`.zip` auto-extraction) and `.syx` import/export. No EPROM image or preset bank is committed in this repository; the lookup tables that do come from Yamaha's EPROM are listed in `NOTICE.md`.
- Workspace upgraded to Rust Edition 2024 (`resolver = "3"`, `rust-version = "1.88"`) with strict `clippy::pedantic` workspace lints.
- Open-source repository documentation and automation (`CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, GitHub Actions CI workflow, and issue/PR templates).

### Changed

- The license identifier is now `GPL-3.0-only` (was `GPL-3.0-or-later`), because FSVR is offered under version 3.0 only. Source files carry a copyright line and an SPDX tag.
- `README.md`, `NOTICE.md` and the plugin's own text now say plainly that lookup tables from Yamaha's EPROM are part of the source and of every build. Earlier text said that no Yamaha data was included, which was wrong.
- CI collects the third-party license texts (`scripts/third_party_licenses.py`) and ships them with every build.
- Boxed `Fs1rState` inside `EngineCmd::SetState` (reducing command queue element size from ~2.9 KB to <= 64 bytes) and routed DAW FX-bypass automation directly on the audio thread without mutex locking.
- Eliminated redundant scratch buffer copies in `Engine::process_block` and heap allocations in `decode_algorithm`.
- Removed unused `rtrb` dependency from `eight-plugin`.
- EPROM files, `.syx` files and bulk dumps are read and parsed off the audio thread. The engine gets a finished patch, or a second device with the EPROM already loaded, which cuts held notes once.
- Knobs 1–4 (E1–E4 on HOME) now move EG attack, EG release, reverb send and pan in every Init patch. They had no destination before. At rest they leave the sound as it was.
- CI builds a zip for macOS (Intel and Apple silicon), Windows and Linux on every push, checks that the plugins load, and publishes them as a release when `main` has notes for a new version in `docs/releases`.
- CI uses a fixed Rust version, and the speed benchmark runs in a test binary of its own.

### Fixed

- Every patch played 40 semitones and 64 cents low, because the master tuning was written with the wrong zero points. Projects and `.syx` files saved before this are corrected when they load.
- Silk Choir was about 20 dB quieter than the other Init patches: its formants sat near 0 Hz. They are now those of an "ah".
- The controller destination list was in the wrong order, so a controller set moved something other than its label said. Patches keep the number they were saved with, so the label of a set made earlier can change.
- Importing an exported `.syx` file brings back the performance, all four voices and the Fseq, not just one of them.
- Changing an effect type takes over the new type's defaults, so the saved project matches what you hear.
- REVERT, the MODIFIED mark and Alt-click go back to the loaded patch again. Every whole-patch edit used to count as a load.
- A selected or imported Fseq is saved with the project and plays again after a reload.
- The host's knobs keep their effect after a patch load, and a MIDI program change shows up in the editor and in the saved project.
- Import and EPROM messages report what happened. A 2 MB file that isn't an FS1R EPROM is refused, and `.mid` is no longer offered.
- The Fseq display reads the frames in the right byte order.
- The bypass switch on the FX page changes the host's parameter as well.
- Renaming keeps spaces as you type and no longer cuts held notes. Turning a part off and on keeps its bank and channel.
- TIME, DIFF and PAR 1 on the FX page no longer clear the upper part of a long value.
