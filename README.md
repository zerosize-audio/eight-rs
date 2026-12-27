# eight-rs

![The HOME page](docs/media/home.png)

eight-rs is a VST3 and CLAP plugin, and an Audio Unit on macOS, for the Yamaha FS1R 8-operator FM and formant synthesizer. Its synthesis core is **[FSVR](https://github.com/musicastudio/FSVR)** (`vendor/FSVR`, included as a git submodule and linked as `fsvrLib`), which rewrites the FS1R's tone generator, formant sequencer, voice filter and YSS236 effects in C++. On top of FSVR, eight-rs adds a Rust (Edition 2024) plugin shell, a [`zerosize-ui`](https://github.com/zerosize-audio/ui) editor in the real FS1R's steel-blue panel palette, and a watertight Sculta 3D CAD model of the 1U rack hardware behind every page.

eight-rs commits no Yamaha EPROM images or factory `.syx` banks of its own. Out of the box it starts with eight clean algorithmic Init patches so you can play and program right away; give it a 2 MB FS1R v1.20 EPROM dump (or any `.syx` bank) and the full factory library opens up.

## Install

The easiest way is the [Zerosize Audio manager](https://github.com/zerosize-audio/manager), which installs and updates eight-rs on macOS, Windows and Linux:

1. Download the manager from its [latest release](https://github.com/zerosize-audio/manager/releases/latest) and open it. It isn't signed, so your system warns you the first time; the manager's [README](https://github.com/zerosize-audio/manager#install) explains how to get past that.
2. Find eight-rs in the list and press **INSTALL**.

The plugins go to your own plugin folders, so you don't need administrator rights, and the manager shows when an update is out.

### By hand

The [latest release](https://github.com/zerosize-audio/eight-rs/releases/latest) has a zip for each system, with the VST3, the CLAP and an `INSTALL.txt`. The one for macOS also has an Audio Unit (`eight-rs.component`) for Logic Pro and GarageBand. You need only the format your DAW uses.

| System | File | Put the plugins in |
| --- | --- | --- |
| macOS 11 or newer, Apple silicon or Intel | `eight-rs-…-macos-universal.zip` | `Components` (Audio Unit), `VST3` and `CLAP` in `~/Library/Audio/Plug-Ins` |
| Windows, 64-bit | `eight-rs-…-windows-x86_64.zip` | `C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP` |
| Linux, x86-64 | `eight-rs-…-linux-x86_64.zip` | `~/.vst3` and `~/.clap` |

You can also [build the plugins yourself](#building).

The macOS build isn't notarized. If your DAW refuses to load it, clear the download flag of the format you use:

```sh
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/Components/eight-rs.component
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/VST3/eight-rs.vst3
xattr -dr com.apple.quarantine ~/Library/Audio/Plug-Ins/CLAP/eight-rs.clap
```

## Get the EPROM

The plugin plays immediately without an EPROM, using its built-in algorithmic Init patches. To unlock the original **384 Performances (`PrA`–`PrC`), 1,408 Voices (256 Native + 1,152 DX7) and 90 Formant Sequences**:

1. Obtain the 2 MB Yamaha FS1R v1.20 EPROM dump from your own FS1R hardware or from the [DBWBP Synth EPROM Dumps archive](https://dbwbp.com/index.php/component/content/article/9-misc/37-synth-eprom-dumps).
2. Open the **SETUP** page (or **PROGRAMS**) in eight-rs and click **CHOOSE EPROM / .ZIP**.
3. Pick the 2 MB `.bin` / `.rom` image — or a `.zip` containing it, which eight-rs extracts automatically into your local application support folder.

The path is saved in `settings.json` and remembered across new plugin instances.

## Presets and SysEx

Without an EPROM loaded, **PROGRAMS** lists eight built-in algorithmic Init templates (`Init 8-Op EP`, `Formant Pad`, `Glass Bell`, `Warm Brass`, `Deep FM Bass`, `Silk Choir`, `Crystal Plk`, `Breath Organ`). Once an EPROM is loaded, switch the **BANK** bar between **INIT**, **EPROM PERF**, **EPROM VOICE** and **EPROM FSEQ** to browse the full hardware library with real patch names and categories.

![The PROGRAMS page](docs/media/programs.png)

- **IMPORT .SYX** loads FS1R voice, performance, formant sequence, or DX7 VCED `.syx` files directly into FSVR.
- **EXPORT .SYX** writes the current edited performance, four parts and four voices as a standard FS1R SysEx bulk-dump stream.
- **NAME** renames the active performance and voice inline, **REVERT** restores the last loaded patch, and DAW projects persist the complete edited SysEx state automatically.

## The editor

Every section of the FS1R has its own page on a fixed `1280 × 960` canvas that scales smoothly with the window: **HOME**, **PROGRAMS**, **PARTS**, **OPS**, **FORMANT**, **FILTER**, **FX**, **ANALYZER** and **SETUP**.

- **HOME** shows the patch stepper, a scoped **RANDOM** generator (`ALL`, `OPS`, `FILTER`, `FX`) with **UNDO**, a clickable signal chain that jumps straight to each section, and eight DAW-automatable performance encoders (`E1`–`E8`: Hardware Knobs 1–4, Cutoff, Resonance, Formant, FM Depth).
- **PARTS** edits all four multitimbral parts (channel, Poly/Mono, note reserve, volume, pan, voiced/unvoiced balance, tuning, note limits, portamento, sends) alongside the eight **Controller Sets** (14 sources, 48 destinations, depth, per-part routing).
- **OPS** gives you all eight voiced FM operators with an interactive 88-algorithm routing diagram, live per-operator level bars, a live waveform plot read straight from FSVR, Spectral Form (`Sine` through `Formant`), Amp EG, Freq EG and key scaling.

![The OPS page](docs/media/ops.png)

- **FORMANT** edits the eight unvoiced formant operators and the Formant Sequence (`Fseq`) transport, loop points, speed ratio and live 8-track formant visualizer.
- **FILTER** pairs the 6-mode Voice Filter (`LPF 24`, `LPF 18`, `LPF 12`, `HPF`, `BPF`, `NOTCH`) and its envelope with both LFOs and the Pitch EG.

![The FILTER page](docs/media/filter.png)

- **FX** controls Reverb (17 types), Variation (29 types), Insertion (41 types) and the 3-band Master Parametric EQ, plotted live from FSVR's `effectFilter`.
- **ANALYZER** taps the stereo output through a lock-free ring for a 4096-point Hann FFT, 31-band 1/3-octave bars, dominant frequency marker, L/R RMS and peak meters, a 24-tap low-pass triggered oscilloscope and a stereo phase correlation bar.

![The ANALYZER page](docs/media/analyzer.png)

### Knobs, scaling and settings

Drag any knob vertically to turn it, and hold **Shift** for fine steps. Scroll-wheel moves by one step, **double-click** opens typed value entry (accepting numbers, units like `dB` / `%`, note names like `C4` / `Bb2`, or enum names), and **Alt/Option-click** resets to the loaded patch's value.

Drag the bottom-right corner grip to resize the window from `50%` (`640 × 480`) to `160%` (`2048 × 1536`) in AU, CLAP and VST3 while keeping the 4:3 aspect ratio; double-click the grip to return to `800 × 600`, or pick a preset under **WINDOW SCALE** on **SETUP**.

**SETUP** also exposes FSVR's engine options (**Polyphony** `32 / 64 / 96 / 128`, **Quality / Speed** `Full` to `Fastest`, **32 Filter Voices**, **14-bit Bend**, **Cutoff Glide**), live SIMD and `× RT` telemetry, and the toggle for the 3D hardware CAD backdrop.

## Good to know and limits

- Every parameter edit from the editor travels to `fsvr::Device` as real Yamaha FS1R MIDI CC or SysEx (`F0 43 10 5E ... F7`), just as a hardware editor talks to an FS1R.
- FSVR runs internally at the hardware's `48 kHz` clock and resamples to any host sample rate (`44.1`–`192 kHz`) through a 64-tap Kaiser-windowed sinc filter.
- On Apple silicon (NEON lane kernels), six sustained voices with Filter, Hall 2 Reverb and Symphonic Variation render at roughly **18× real time** in `--release` (verified by `cargo test --workspace --release`).
- **Scope & limits:** eight-rs is an offline instrument plugin — it makes no network requests, bundles no copyrighted Yamaha firmware or `.syx` banks, and does not send live MIDI/SysEx out to external hardware units. macOS on Apple silicon is the primary tested platform (including `auval` validation for the Audio Unit); Windows and Linux builds aren't regularly tested yet.

## Building

You need Rust 1.88 or newer, CMake 3.24 or newer, and a C++20 compiler. Clone with `--recursive` so the `vendor/FSVR` and `synp` submodules come along:

```sh
git clone --recursive https://github.com/zerosize-audio/eight-rs.git
cd eight-rs

# Run core, FSVR self-test, scale/resize and plugin tests
cargo test --workspace --release

# Bundle VST3 & CLAP plugins into target/bundled/eight-rs.{vst3,clap}
cargo xtask bundle eight-plugin --release

# Bundle macOS Audio Unit v2 into target/auv2/eight-rs.component
cmake -S packaging/auv2 -B target/auv2 -DCMAKE_BUILD_TYPE=Release
cmake --build target/auv2 --parallel
```

On Linux, install the X11, Wayland and OpenGL development headers first:

```sh
sudo apt install libgl-dev libx11-xcb-dev libxcb1-dev libxcb-dri2-0-dev libxcb-icccm4-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcursor-dev libxkbcommon-x11-dev libwayland-dev
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for lint/test gates, [CHANGELOG.md](CHANGELOG.md) for release history, and [SECURITY.md](SECURITY.md) for the offline trust model and vulnerability reporting.

## License and credits

**eight-rs** is licensed under the **GNU General Public License v3.0** ([LICENSE](LICENSE)), matching its synthesis core. Full provenance and third-party terms are in [NOTICE.md](NOTICE.md).

- **Synthesis core:** Built on top of **[FSVR](https://github.com/musicastudio/FSVR)** (GPL-3.0) by Musica Studio, James Hansen, Wouter van Nifterick, Zhiyuan Wan (`rgwan`) and contributors, including [synp](https://github.com/WouterVanNifterick/synp) (MIT). See `vendor/FSVR/NOTICE.md` for upstream's provenance notes.
- **UI kit:** Built on [zerosize-ui](https://github.com/zerosize-audio/ui) (Apache-2.0, with Geist & Geist Mono under SIL OFL 1.1).
- **Plugin & window layer:** [nih-plug](https://github.com/robbert-vdh/nih-plug) (ISC) and [egui-baseview](https://github.com/BillyDM/egui-baseview) (MIT / Apache-2.0), vendored in `vendor/` with HiDPI zoom and AU/CLAP/VST3 resize-drag patches following [bluebox](https://github.com/zerosize-audio/bluebox) and [k5000rs](https://github.com/zerosize-audio/k5000rs).
- **Audio Unit:** [clap-wrapper](https://github.com/free-audio/clap-wrapper) v0.18.0 (MIT) with Apple's AudioUnitSDK.
- **3D CAD:** Parametric Yamaha FS1R model authored in Sculta (`cad/eight.sculta`).

eight-rs is an independent project. It is not affiliated with, endorsed by or supported by Yamaha Corporation, Musica Studio or Steinberg. Yamaha and FS1R are trademarks of Yamaha Corporation; VST is a trademark of Steinberg Media Technologies GmbH.
