# Changelog

All notable changes to **eight-rs** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Workspace upgraded to Rust Edition 2024 (`resolver = "3"`, `rust-version = "1.88"`) with strict `clippy::pedantic` workspace lints.
- Open-source repository documentation and automation (`CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, GitHub Actions CI workflow, and issue/PR templates).

### Changed

- The license identifier is now `GPL-3.0-only` (was `GPL-3.0-or-later`), because FSVR is offered under version 3.0 only. Source files carry a copyright line and an SPDX tag.
- `README.md`, `NOTICE.md` and the plugin's own text now say plainly that lookup tables from Yamaha's EPROM are part of the source and of every build. Earlier text said that no Yamaha data was included, which was wrong.
- The README no longer links to a third-party EPROM archive, and no longer describes releases that don't exist yet.
- CI collects the third-party license texts (`scripts/third_party_licenses.py`) and ships them with the macOS bundles.
- Boxed `Fs1rState` inside `EngineCmd::SetState` (reducing command queue element size from ~2.9 KB to <= 64 bytes) and routed DAW FX-bypass automation directly on the audio thread without mutex locking.
- Eliminated redundant scratch buffer copies in `Engine::process_block` and heap allocations in `decode_algorithm`.
- Removed unused `rtrb` dependency from `eight-plugin`.

## [0.1.0] - 2026-12-27

### Added

- Safe Rust FFI bridge (`eight-core`) wrapping the GPL-3.0 [FSVR](https://github.com/musicastudio/FSVR) Yamaha FS1R synthesis core (`vendor/FSVR` submodule), including upstream `selfTest` integration and typed FS1R SysEx bulk-dump / parameter-change encoders.
- Real 2 MB Yamaha FS1R v1.20 EPROM catalog reader (`EpromCatalog`) with automatic 16-bit byte-swap detection, parsing all 384 Performances, 1,408 Voices (256 Native + 1,152 DX7), and 90 Formant Sequences with real names and categories.
- Nine-page `zerosize-ui` editor (`HOME`, `PROGRAMS`, `PARTS`, `OPS`, `FORMANT`, `FILTER`, `FX`, `ANALYZER`, `SETUP`) in the FS1R steel-blue panel palette with WCAG-verified contrast, interactive 88-algorithm routing graph, live FSVR operator waveform & EQ plots, and a 4096-point FFT + triggered oscilloscope analyzer.
- Watertight parametric Yamaha FS1R 1U rack 3D CAD model (`cad/eight.sculta`) rendered as an OpenGL 3.2 Core architectural hidden-line backdrop (`bg3d.rs`).
- Whole-window HiDPI scaling (`50%`–`160%`) and aspect-locked resize-drag fixes across AUv2, CLAP, and VST3, plus macOS Audio Unit v2 packaging (`packaging/auv2` via `clap-wrapper` v0.18.0) verified with `auval -v aumu Fs1r ZszA`.
- Bring-Your-Own EPROM (`.bin`/`.rom`/`.zip` auto-extraction) and `.syx` import/export. No EPROM image or preset bank is committed in this repository; the lookup tables that do come from Yamaha's EPROM are listed in `NOTICE.md`.
