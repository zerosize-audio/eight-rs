# License, Attribution & Provenance

**eight-rs** is free software licensed under the **GNU General Public License version 3.0** (see [LICENSE](LICENSE)).

## Core Synthesis Engine: FSVR (GPLv3)

**eight-rs** is built directly on top of **[FSVR (Formant Synthesizer Virtual Rack)](https://github.com/musicastudio/FSVR)**, included as a git submodule at `vendor/FSVR`.

- **Authors & Contributors:** Musica Studio, James Hansen (`jameshansen`), Wouter van Nifterick (`WouterVanNifterick`), Zhiyuan Wan (`rgwan`), Mario Kruselj (`mkruselj`), and FSVR contributors.
- **License:** GNU General Public License v3.0 (`vendor/FSVR/LICENSE`).
- **Provenance notice:** Please review `vendor/FSVR/NOTICE.md` for full upstream provenance details, including upstream's disclosure regarding Yamaha FS1R v1.20 EPROM-extracted lookup tables in `vendor/FSVR/src/fs1r/`. `eight-rs` does not commit or bundle FSVR's `presets/` or `demosongs/` directories; factory banks are loaded at runtime via Bring-Your-Own EPROM or user `.syx` files.

## Third-Party Libraries & Tools

- **[synp](https://github.com/WouterVanNifterick/synp)** (submodule of `vendor/FSVR`): MIT License (SQLite public domain), spec CC BY 4.0.
- **[zerosize-ui](https://github.com/zerosize-audio/ui)**: Apache License 2.0 (compatible with GPLv3). Embeds Geist & Geist Mono fonts under SIL Open Font License 1.1.
- **[nih-plug](https://github.com/robbert-vdh/nih-plug)** & `nih_plug_egui` (vendored in `vendor/` with HiDPI resize & keyboard bridge patches from `zerosize-audio/bluebox`): ISC License (compatible with GPLv3).
- **[egui-baseview](https://github.com/BillyDM/egui-baseview)** (vendored in `vendor/egui-baseview` with `zoom_factor`, `PointerHold`, and `restated_pointer` AU/CLAP/VST3 resize-drag patches): MIT / Apache-2.0 License (compatible with GPLv3).
- **[clap-wrapper](https://github.com/free-audio/clap-wrapper)** (`packaging/auv2`, v0.18.0): MIT License (wraps the CLAP plugin into a macOS AUv2 `.component` with full resize-grip support).
- **Sculta**: Used to author and export the parametric 3D CAD mesh (`cad/eight.sculta` → `crates/eight-plugin/assets/eight_cad.glb`).

## Trademarks

Yamaha and FS1R are trademarks of Yamaha Corporation. VST is a trademark of Steinberg Media Technologies GmbH. This project is not affiliated with, endorsed by, or connected to Yamaha Corporation or Steinberg in any way.
