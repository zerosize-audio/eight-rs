# License, credits and provenance

Copyright (C) 2026 Zerosize Audio

**eight-rs** is free software: you can redistribute it and modify it under the terms of the **GNU General Public License, version 3.0** (see [LICENSE](LICENSE)). It comes without any warranty, not even the implied warranty of merchantability or fitness for a particular purpose.

That license covers the code. It doesn't cover the Yamaha data described next.

## Yamaha data

The emulation depends on lookup tables that were extracted from the FS1R's v1.20 EPROM. They are Yamaha's data, not the work of this project or of FSVR, and neither project can license them to you.

**In the source, and compiled into every build of the plugin:**

- `vendor/FSVR/src/fs1r/tables.h`: conversion tables, such as velocity curves, level scaling and pan.
- `vendor/FSVR/src/fs1r/algorithms.h`: the words that describe the 88 algorithms.
- `vendor/FSVR/src/fs1r/rom_tables.h` and `rom_tables.cpp`: 12,329 bytes of constants, curves and parameter ranges for the effects and filters.
- `ALG_WORDS` in `crates/eight-core/src/sysex.rs`: a copy of the bytes in `algorithms.h`, used to draw the algorithm graph.

**In the FSVR submodule, but not used by eight-rs or compiled into it:**

- `vendor/FSVR/presets/`, and the packed copies in `vendor/FSVR/plugin/generated/`: the factory voices, performances and formant sequences, and Yamaha's Bonus Tool Pack.
- `vendor/FSVR/demosongs/`: the demo songs.

A recursive clone downloads these too.

**Not included anywhere:** the FS1R's firmware and the complete EPROM image. The plugin reads an EPROM image only if you give it one.

[`vendor/FSVR/NOTICE.md`](https://github.com/musicastudio/FSVR/blob/main/NOTICE.md) has upstream's own account of where each part comes from. If you plan to redistribute eight-rs, take the tables into account.

## FSVR

The synthesis core is **[FSVR](https://github.com/musicastudio/FSVR)** (Formant Synthesizer Virtual Rack), a git submodule at `vendor/FSVR`, under the GNU General Public License v3.0.

It is by Musica Studio, James Hansen (`jameshansen`), Wouter van Nifterick (`WouterVanNifterick`), Zhiyuan Wan (`rgwan`), Mario Kruselj (`mkruselj`) and the FSVR contributors.

The build compiles a **modified** copy of it: `crates/eight-core/patches/fsvr-xmod.patch` adds the inputs and outputs that XMOD needs, made for eight-rs in December 2026 and under the same license. The submodule itself is unchanged.

## Other components

| Component | Used for | License |
| --- | --- | --- |
| [synp](https://github.com/WouterVanNifterick/synp) (submodule of FSVR) | FSVR's patch file format | MIT; its SQLite is public domain, its spec CC BY 4.0 |
| [zerosize-ui](https://github.com/zerosize-audio/ui) | Editor controls | MIT or Apache-2.0 |
| [randomize](https://github.com/zerosize-audio/randomize) | **RANDOM** | MIT or Apache-2.0 |
| Geist and Geist Mono (in zerosize-ui and `docs/help`) | Fonts | SIL Open Font License 1.1 |
| [nice-plug](https://codeberg.org/RustAudio/nice-plug) (`nice-plug` and `nice-plug-core` in `vendor/`, modified) | Plugin framework | ISC |
| [vst3](https://crates.io/crates/vst3) | VST3 bindings | MIT or Apache-2.0 |
| [egui-baseview](https://codeberg.org/RustAudio/egui-baseview) (in `vendor/`, modified) | Editor window | MIT or Apache-2.0 |
| [baseview](https://github.com/RustAudio/baseview) (in zerosize-ui, modified) | Editor window | MIT or Apache-2.0 |
| [egui](https://github.com/emilk/egui) | Editor drawing | MIT or Apache-2.0; its default fonts OFL 1.1 and Ubuntu Font License 1.0 |
| [clap-wrapper](https://github.com/free-audio/clap-wrapper) v0.18.0 (fetched by the Audio Unit build) | Audio Unit | MIT |
| [AudioUnitSDK](https://github.com/apple/AudioUnitSDK) (fetched by clap-wrapper) | Audio Unit | Apache-2.0 |

The READMEs in `vendor/nice-plug`, `vendor/nice-plug-core` and `vendor/egui-baseview` describe what was changed there. The UI kit says what it changed in baseview.

The remaining Rust dependencies are listed in `Cargo.lock`. `scripts/third_party_licenses.py` collects the license texts of everything that is linked, and a link to the matching source, into `target/licenses`. That folder has to go with any binary you distribute.

The 3D model (`cad/eight.sculta`, exported to `crates/eight-plugin/assets/eight_cad.glb`) was made for this project in Sculta, from a photo of the front panel and the Owner's Manual.

## Trademarks

Yamaha and FS1R are trademarks of Yamaha Corporation. VST is a trademark of Steinberg Media Technologies GmbH. The names are used only to say which instrument is emulated and which plugin format is supported. This project is not affiliated with, endorsed by or connected to either company.
