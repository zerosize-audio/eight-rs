# eight-rs

![The HOME page](docs/media/home.png)

A Yamaha FS1R as a VST3 and CLAP plugin, and an Audio Unit on macOS. The FS1R is the 1998 rack synth that pairs eight FM operators with eight formant operators, so it can do glassy electric pianos and also vowels, choirs and things that nearly talk.

The sound comes from [FSVR](https://github.com/musicastudio/FSVR), an open-source rewrite of the FS1R's tone generator, filter and effects in C++. eight-rs puts it in a plugin with a full editor: every section of the synth has its own page, every parameter can be edited, and nothing is behind a two-line display.

It plays right away with eight Init patches of its own. Load a dump of the FS1R's EPROM and the factory library appears too.

The [user guide](https://zerosize-audio.github.io/eight-rs/) explains every page and knob, with drawings you can play with. The **?** in the plugin's header opens it at the part about the page you are on. It is `docs/index.html`, and a test keeps its tables in step with the editor.

## Install

The easiest way is the [Zerosize Audio manager](https://github.com/zerosize-audio/manager), which installs and updates eight-rs on macOS, Windows and Linux:

1. Download the manager from its [latest release](https://github.com/zerosize-audio/manager/releases/latest) and open it. It isn't signed, so your system may warn you the first time; the manager's [README](https://github.com/zerosize-audio/manager#install) explains how to get past that.
2. Find eight-rs in the list and press **INSTALL**.

The manager puts the plugins in the folders below and shows when an update is out. Windows asks for permission at each install, because those folders are shared by all users.

### By hand

Download the zip for your system from the [latest release](https://github.com/zerosize-audio/eight-rs/releases/latest), or [build the plugins yourself](#building). Follow `INSTALL.txt` in the zip, and copy the format your DAW uses:

| System | Put the plugins in |
| --- | --- |
| macOS | `Components` (Audio Unit), `VST3` and `CLAP` in `~/Library/Audio/Plug-Ins` |
| Windows, 64-bit | `C:\Program Files\Common Files\VST3` and `C:\Program Files\Common Files\CLAP` |
| Linux, x86-64 | `~/.vst3` and `~/.clap` |

## Get the EPROM

You don't need an EPROM to play. It adds the factory library: 384 performances, 1,408 voices (256 native and 1,152 from the DX7) and 90 formant sequences.

1. Get a v1.20 EPROM image, which is 2 MB. You can dump the one in your own FS1R, or try finding it on websites like [dbwbp.com](https://dbwbp.com/) and others. Yamaha doesn't offer it as a download, and this project can't give you one. Those sites have nothing to do with this project, and the image is Yamaha's copyright, so check what the law where you live allows.
2. In the plugin, open **SETUP** and click **CHOOSE EPROM / .ZIP**, or drop the file on the plugin window.
3. Pick the `.bin` or `.rom` file, or a `.zip` with it inside. The choice is remembered for new plugin instances too.

Please don't put the image in an issue here.

## Patches

**PROGRAMS** lists the eight Init patches. With an EPROM loaded, the **BANK** bar also has **EPROM PERF**, **EPROM VOICE** and **EPROM FSEQ**, with the factory names and categories. A performance replaces everything, a voice goes into the active part, and an Fseq is a formant sequence: the recorded movement that makes a patch speak.

![The PROGRAMS page](docs/media/programs.png)

- **IMPORT .SYX**, or a `.syx` file dropped on the plugin window, loads FS1R performances, voices and formant sequences, DX7 voices and 32-voice banks, and DX7II and TX802 performances. A file with several patches opens as a list under **.SYX FILE** on the **BANK** bar of **PROGRAMS**, with the first one loaded; click any other to load it. A file made with **EXPORT** comes back whole.
- A performance from a bank can use voices that aren't in the file. Load your EPROM for the preset ones; the status line says if something is missing.
- **EXPORT .SYX** writes the performance and its four voices as standard FS1R bulk dumps.
- **NAME** renames the patch, and **REVERT** goes back to the one you loaded.

Your DAW project saves the whole edited patch.

## The editor

- **HOME** has eight knobs you can automate from the DAW, the signal chain (click a block to open its page), and **RANDOM**, which makes a new patch.

  **TYPE** says what **RANDOM** should make: a bass, a pad, a kick, something weird or one of 12 others. **AMOUNT** sets how far it moves from the current patch, and **SCOPE** keeps it to the operators, the filter or the effects. It sets 712 parameters, but leaves the volume, pan and controllers alone. With **AMOUNT** at 100% and **SCOPE** on ALL you get one whole new sound: the other parts and the formant sequence are turned off, and the part plays on every key and on the main MIDI channel. Turn parts back on in **PARTS**. **UNDO** takes it back.

- **PARTS** sets up the four parts: volume, pan, tuning, note range, portamento and sends. The eight controller sets below decide what the mod wheel, knobs and other sources move.
- **OPS** edits the eight FM operators, with the 88 algorithms drawn as a graph and a live plot of each operator's waveform.

![The OPS page](docs/media/ops.png)

- **FORMANT** edits the eight unvoiced operators, which make breath and consonants, and the formant sequence: speed, loop points and a view of its eight tracks.
- **FILTER** has the filter and its envelope, both LFOs and the pitch envelope.

![The FILTER page](docs/media/filter.png)

- **FX** has the reverb, variation and insertion effects with all their settings, and the master EQ, with its curve drawn as you turn it.

![The FX page](docs/media/fx.png)

- **ALL PARAMS** lists every parameter of the FS1R by name, also the ones that no other page has, such as the system settings. Type in **FIND** to search them all.

![The ALL PARAMS page](docs/media/all_params.png)

- **XMOD** lets the Zerosize synths that run at the same time modulate each other, up to audio rate, also from other tracks. Pick a source and a destination in any of them. eight-rs sends its parts, operators, envelopes, LFOs and formant sequence, and nearly every parameter of the FS1R that is an amount can be moved. A voice's and an operator's parameters move in all four parts at once. The routes are saved in your DAW project.

  While a route moves eight-rs, it adds a little latency, a host buffer and 4 ms, and reports it to your DAW, so notes and modulation are both on time when the song plays. Played live, it answers that much later. Without such a route nothing changes. Routes in a loop, such as two synths that move each other, stay about a buffer late, and the page shows it. Logic Pro and GarageBand may need the plugin reloaded after the first route is added or the last one removed.

![The XMOD page](docs/media/xmod.png)

- **ANALYZER** shows the output as a spectrum, an oscilloscope, level meters and stereo correlation.

![The ANALYZER page](docs/media/analyzer.png)

- **SETUP** has the EPROM, the polyphony (32 to 128 voices), a quality setting for slower machines, the window size, and a switch for the 3D model of the rack behind the pages.

SETUP → DAC EMULATION adds the FS1R's output stage: the converter and the analog filters behind it. The treble gets slightly softer, by 0.4 dB at 10 kHz and 1.8 dB at 20 kHz. It is off at first, and the difference is subtle. [What is modelled and what isn't](docs/DAC.md) is written down.

Drag a knob up or down to turn it, with **Shift** for fine steps, or use the scroll wheel. **Double-click** to type a value: numbers, note names like `C4` and names like `HPF` all work. **Alt-click** (Option on a Mac) goes back to the loaded patch's value.

Drag the bottom-right corner to resize the window, from 50% to 160%. Double-click the corner to go back to the default size.

## Good to know

- macOS on Apple silicon is where this gets played and tested. CI builds and tests all three systems, but nobody has played the Windows, Linux and Intel Mac builds much, so bug reports are welcome.
- Six held notes with the filter, reverb and variation on render at about 18 times real time on Apple silicon.
- The engine runs at 48 kHz, as the hardware does, and is resampled to your project's rate.
- The editor sends the engine the same MIDI and SysEx messages a hardware editor would. They stay inside the plugin: it can't control a real FS1R.
- The plugin makes no network requests.

## Building

You need Rust 1.95 or newer, CMake 3.24 or newer, a C++20 compiler and libclang. Apple's command line tools have libclang; on Windows install [LLVM](https://releases.llvm.org). Clone with `--recursive` so the `vendor/FSVR` and `synp` submodules come along:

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

On Linux, install the X11, Wayland and OpenGL development headers and libclang first:

```sh
sudo apt install libgl-dev libx11-xcb-dev libxcb1-dev libxcb-dri2-0-dev libxcb-icccm4-dev libxcb-shape0-dev libxcb-xfixes0-dev libxcursor-dev libxkbcommon-x11-dev libwayland-dev libclang-dev
```

If you pass a build on to someone else, run `python3 scripts/third_party_licenses.py` and include the `target/licenses` folder it writes.

To release, set the version in `Cargo.toml` and push notes for it in `docs/releases/<version>.md` to `main`. GitHub then builds all three systems, tags the commit and publishes the release. A version with a suffix, such as `0.2.0-beta.1`, becomes a pre-release. Notes named `<version>.draft.md` release nothing.

[CONTRIBUTING.md](CONTRIBUTING.md) lists the checks to run before a pull request, and [SECURITY.md](SECURITY.md) says how to report a vulnerability.

## Legal

eight-rs is an independent project, not affiliated with or endorsed by Yamaha, Musica Studio or Steinberg. Yamaha and FS1R are trademarks of Yamaha Corporation, and VST is a trademark of Steinberg Media Technologies GmbH. The names only say which instrument is emulated and which plugin format is supported.

**Some of Yamaha's data is part of this project.** The emulation needs lookup tables that FSVR extracted from the FS1R's EPROM: the algorithm descriptions, velocity and level curves, and effect and filter constants. They are in the source and in every build, they belong to Yamaha, and the GPL doesn't cover them. The FSVR submodule also has Yamaha's factory presets and demo songs, which eight-rs doesn't use or build in. The firmware and the full EPROM image aren't included. [NOTICE.md](NOTICE.md#yamaha-data) lists the files.

## License and credits

eight-rs is under the [GNU General Public License v3.0](LICENSE), because FSVR is. [NOTICE.md](NOTICE.md) has the full list of components and their licenses.

- **Synthesis core:** [FSVR](https://github.com/musicastudio/FSVR) by Musica Studio, James Hansen, Wouter van Nifterick, Zhiyuan Wan (`rgwan`), Mario Kruselj and contributors. None of this would exist without their work.
- **Plugin framework:** [nice-plug](https://codeberg.org/RustAudio/nice-plug), which began as [nih-plug](https://github.com/robbert-vdh/nih-plug), and [egui-baseview](https://codeberg.org/RustAudio/egui-baseview), with changes shared with our other synths.
- **Editor controls:** [zerosize-ui](https://github.com/zerosize-audio/ui).
- **RANDOM:** [randomize](https://github.com/zerosize-audio/randomize), shared with our other synths.
- **Audio Unit:** [clap-wrapper](https://github.com/free-audio/clap-wrapper) and Apple's AudioUnitSDK.
