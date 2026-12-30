# Contributing to eight-rs

Contributions are welcome — bug reports, DSP/UI fixes, Linux/Windows build fixes, and documentation improvements.

## Repository Rules

1. **No new Yamaha data.** Never commit Yamaha EPROM dumps (`.bin`, `.rom`), factory `.syx` banks, or vendor PDFs. The clean-repo check (`./scripts/audit_clean_repo.sh`) must exit `0`. It checks file names in this repository only: not the FSVR submodule, and not tables written into source code. The Yamaha tables that are already here are listed in [NOTICE.md](NOTICE.md#yamaha-data); say where the data came from if you add or change a table.
2. **Respect upstream FSVR.** `vendor/FSVR` is tracked as a git submodule. Fixes to the synthesis engine belong upstream at [musicastudio/FSVR](https://github.com/musicastudio/FSVR) rather than ad-hoc edits inside the submodule. What XMOD needs is the one exception: [`crates/eight-core/patches/fsvr-xmod.patch`](crates/eight-core/patches/fsvr-xmod.patch), which `build.rs` applies to a copy. It must not change a sample while nothing is routed, and has to be made again when the submodule moves and it no longer applies.
3. **License compatibility.** `eight-rs` is licensed under the **GNU GPL v3.0** (`GPL-3.0-only`), the version FSVR is under. All contributions must be compatible with GPLv3, and any new crate dependency must be GPLv3-compatible.

## Local Setup

Requirements: **Rust 1.89+**, **CMake 3.24+**, a **C++20 compiler** and **libclang**.

```sh
git clone --recursive https://github.com/zerosize-audio/eight-rs.git
cd eight-rs
```

If you cloned without `--recursive`:

```sh
git submodule update --init --recursive
```

## Quality Checks

Run these before opening a pull request:

```sh
# Formatting (Rust 2024 style)
cargo fmt --all -- --check

# Strict pedantic lints across all workspace crates & targets
cargo clippy -p eight-core -p eight-plugin -p xtask --all-targets -- -D warnings

# Full unit, FSVR self-test, audio, and scale/resize test suite
cargo test --workspace --release

# Verify no forbidden ROM / SysEx / PDF files are tracked
./scripts/audit_clean_repo.sh
```

On macOS, when changing plugin or UI windowing behavior, also verify bundling and AU validation:

```sh
cargo xtask bundle eight-plugin --release
cmake -S packaging/auv2 -B target/auv2 -DCMAKE_BUILD_TYPE=Release
cmake --build target/auv2 --parallel
```

## Commit Style

Please use [Conventional Commits](https://www.conventionalcommits.org/) (`feat(ops): ...`, `fix(auv2): ...`, `docs(readme): ...`, `refactor(core): ...`, `chore(ci): ...`) so release notes stay clean and auditable.
