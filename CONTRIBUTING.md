# Contributing to HellDive

Thank you for helping build **HellDive**, an open-source, clean-room, privacy-first Windows desktop agent licensed under **Apache-2.0**.

## Prerequisites (Windows `x86_64`)
- Windows 10 (2004+) or Windows 11 (`x86_64`)
- Visual Studio 2022 Build Tools (`Desktop development with C++` + Windows SDK)
- Rust pinned in `rust-toolchain.toml` (`clippy` + `rustfmt`)
- Node.js (LTS) + npm
- Python 3 (for `scripts/ci/repo_checks.py`)

> **Windows path-length tip:** If you hit `LNK1104`, set a short target dir:
> ```powershell
> $env:CARGO_TARGET_DIR = "C:\ht"
> ```

## Local Verification (Run Before Opening a PR)
All default tests must run **offline** (no API keys, no live mouse/keyboard, no real screen capture). Only `crates/win-backend/tests/fixture_e2e.rs` touches the live Windows desktop (`-- --ignored --test-threads=1`).

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace
python scripts/ci/repo_checks.py
```

When touching `apps/desktop`:
```powershell
npm --prefix apps/desktop ci
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

## Rules
- **Exact dependency pins:** every workspace dependency in `Cargo.toml` must use `=x.y.z`, keep `--locked` builds green, and comply with `deny.toml`.
- **Clean-room only:** never copy code from external agents or unrelated repositories.
- **Safety & privacy invariants:** never weaken `crates/gate` monotonicity (`Deny > Ask > Allow`), never log or return API keys/typed passwords, and keep new commands fail-closed.
- **Branching:** open focused PRs from short-lived branches (`p1/*`–`p4/*`, `feat/*`, `fix/*`) into `main`. All 4 CI checks must pass before merging.

See [TEAM_SPLIT.md](./TEAM_SPLIT.md) for ownership boundaries and [SECURITY.md](./SECURITY.md) for reporting vulnerabilities.
