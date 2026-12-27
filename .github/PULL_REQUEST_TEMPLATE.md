## Summary

<!-- What changed and why? -->

## Checklist

- [ ] `cargo fmt --all -- --check` passes
- [ ] `cargo clippy -p eight-core -p eight-plugin -p xtask --all-targets -- -D warnings` passes
- [ ] `cargo test --workspace --release` passes
- [ ] `./scripts/audit_clean_repo.sh` exits `0` (zero ROMs / SysEx / PDFs tracked)
- [ ] `CHANGELOG.md` updated for user-facing changes
