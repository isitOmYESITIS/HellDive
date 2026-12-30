## Summary
- What changed and why?

## Area
- [ ] P1 (`protocol`, `config`, `storage`, `brain`, `server`, `cli`)
- [ ] P2 (`win-backend`, `audio`, `fixture`, `tests/e2e`)
- [ ] P3 (`lines`, `gate`, `privacy`, `providers`, `decide`, `live`, `point`)
- [ ] P4 (`apps/desktop`, `.github`, `scripts`, `docs`, `deny.toml`)

## Verification
- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --locked --workspace --all-targets -- -D warnings`
- [ ] `cargo test --locked --workspace` (offline — no API keys or real mouse/keyboard)
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace`
- [ ] `python scripts/ci/repo_checks.py`
- [ ] If touching `apps/desktop`: `npm run build` and `src-tauri` `fmt` / `clippy -D warnings` / `test`

## Safety & Privacy Checklist
- [ ] Zero secrets, API keys, or typed text printed, logged, or returned to WebView
- [ ] New dependencies pinned to exact versions (`=x.y.z`) and Apache-2.0 compatible
- [ ] Fail-closed behavior preserved for safety gate, parser, and URL/origin checks
- [ ] Clean-room change (zero copied code)
