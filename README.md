<div align="center">
  <img src="apps/desktop/public/helldive-mark.svg" alt="HellDive mark" width="64" height="64" />
  <h1>HellDive</h1>
  <p><strong>Open-source, model-agnostic, privacy-first Windows desktop agent.</strong></p>
  <p>Pure Rust backend · Tauri v2 + SolidJS desktop shell · Windows 10 (2004+) &amp; Windows 11 (<code>x86_64</code>)</p>
  <p>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-18181b?style=flat-square&logo=windows&logoColor=22c55e" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/rust-1.100.1-18181b?style=flat-square&logo=rust&logoColor=22c55e" alt="Rust 1.100.1" />
    <img src="https://img.shields.io/badge/desktop-Tauri%20v2-18181b?style=flat-square&logo=tauri&logoColor=22c55e" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/license-Apache--2.0-22c55e?style=flat-square" alt="Apache-2.0 License" />
  </p>
</div>

---

HellDive is a clean-room, open-source alternative to OpenAI Skydive built exclusively for Windows. It pairs a zero-Python, pure Rust core with a lightweight Tauri v2 desktop UI, supporting cloud vision models, local Ollama models, and offline dry-run planning without remote telemetry.

> **Project status:** Active early development (M1/M2). Twelve core Rust crates (`protocol`, `config`, `lines`, `gate`, `decide`, `privacy`, `providers`, `storage`, `brain`, `win-backend`, `audio`, `fixture` — **184 passing unit tests**, 1 opt-in live test) and the Tauri v2 + SolidJS desktop shell (**12 unit tests**, **196 total passing tests**, live `list_windows`, live `Win32HookBackend` + `helldive://hook-event` wiring, virtual-screen multi-monitor overlay sizing, real Windows Credential Manager IPC, `readiness.json`, rotating scrubbed `brain.log`, DPI helper, overlay limits & 60 fps benchmark, accessibility pass, free-placed floating dot with 420 ms Genie animation & native drag, verified WiX MSI + NSIS release installers, CI/CodeQL/Scorecard/Release workflows, `docs/` + SHA-256 `install.ps1`) are implemented and tested. P2 (Win32 GDI/UIA/input/hooks + pure-Rust audio pipeline) and P4↔P2 desktop wiring are complete; future upgrades include optional `windows` COM WGC/D3D11 + `IUIAutomationCacheRequest`, optional `cpal`/`ort`/`whisper-rs` live audio drivers, P1 live brain/server/CLI/MCP, and release-day updater signing (see [HELLDIVE_PLAN.md](./HELLDIVE_PLAN.md)).

## Key Principles

- **Windows-only, native architecture:** Designed around `Windows.Graphics.Capture`, D3D11, UI Automation, paced `SendInput`, low-level keyboard/mouse hooks, WASAPI, and Windows Credential Manager. No bundled Python runtime or cross-platform abstraction bloat.
- **Model-agnostic:** Bring your own API key (OpenAI, Anthropic, Gemini, OpenRouter, Vercel AI Gateway, DeepSeek), run local/self-hosted vision models (Ollama, LM Studio, vLLM, or any OpenAI-compatible HTTPS/loopback endpoint), or use the offline Demo mode.
- **Fail-closed safety by default:** Every action is evaluated through a pure, zero-I/O safety gate before execution. Parse errors, invalid risk scores, oversized payloads, and regex backtrack limits never allow an action.
- **Privacy without telemetry:** Zero remote analytics or tracking. Secrets are write-only at the UI boundary and redacted in `Debug` implementations. The overlay excludes itself from screen capture via `WDA_EXCLUDEFROMCAPTURE`.

## Execution Modes

| Mode | Behavior | Moves User Pointer |
| :--- | :--- | :---: |
| **Dry-run** | Plans steps and draws targets on screen; posts zero clicks or keystrokes. | No |
| **Background** | Targets a specific app through UI Automation and scoped input. | No |
| **Drive** | Uses the real mouse and keyboard (opt-in; moving or typing pauses immediately). | Yes |
| **Guide** | Explains and annotates on screen with boxes, arrows, steps, and notes. | No |

## Safety & Privacy Model

- **Target-aware Layer 1–4 gate (`crates/gate`):**
  - `CommandContext` (terminals, shells, Run box, `code.exe`, `explorer.exe`, uncontextualized text, and unknown apps): hard-denies destructive Windows/POSIX commands (with de-obfuscation for carets, backticks, quotes, line continuations, fullwidth ASCII, bidi marks, static `%COMSPEC%`, wrapper unwrapping, and colon-attached flags). Only an explicit exact read-only safe list returns `Allow`; everything else requires confirmation.
  - `TextApp` (browsers, chat, and email apps): permits ordinary text; command-shaped text requires confirmation because browsers can host web terminals.
  - `PlainTextEditor` (`notepad.exe`, `wordpad.exe`, `winword.exe`): prose is never hard-denied; script-shaped commands ask for confirmation.
- **Monotonic verdicts:** `Deny > Ask > Allow`. No downstream layer can downgrade an `Ask` or `Deny`, and Layer 2/Layer 4 protections (credentials, payments, closing windows, `Shift+Delete`, `Ctrl+Enter`, `Win+X`, `Ctrl+Alt+Del`) hold even when general confirmations are turned off.
- **Anti-type-ahead confirmation capsule:** Non-activating floating prompt (`WS_EX_NOACTIVATE`) with a `350 ms` arming delay and no `Enter`-to-approve shortcut.
- **Redaction by default:** `WireCommand` redacts `type`/`write` payloads and base64 blobs in `Debug`; `MediaFrame` summarizes payloads as `[N bytes]` and enforces a `16 MiB` limit (`MAX_MEDIA_PAYLOAD_LEN`) atomically before encoding or returning decoded slices.
- **Global kill switch:** `Esc` pressed twice within 1 second is reserved across all modes to halt active execution and release held inputs.

## Component Status

| Path | Role | Status | Tests |
| :--- | :--- | :--- | :---: |
| `crates/protocol` | Wire envelopes (`SessionCreate`, `ClientEvent`, `BrainEvent`), command structs, binary media codec (`>BdI`, `16 MiB` cap), dyn-compatible async trait seams | Implemented | 21 |
| `crates/config` | Layered TOML/env/CLI config (BOM-safe, TOCTOU-safe bounded read, atomic `apply_toml`), untrusted CWD blocklist, HTTP/WS URL & proxy-bypass guard, `config_demo` example | Implemented | 7 |
| `crates/lines` | Line-stream command parser, coordinate transforms (`Pixels` / `Norm1000`), 14-primitive draw grammar + `DrawLimiter` + fail-closed `GUIDE_VERBS` & `InstantCommand` allowlists, key normalization, safe URL/`mailto:` validator with embedded IANA TLD list (1,435 entries), instant commands | Implemented | 30 |
| `crates/gate` | Pure zero-I/O Layers 1–4 safety gate, shell de-obfuscation, Hinglish/negation rules, hash-only repeat-send guard, fail-closed fast-path tier, backtrack-capped `fancy-regex` rules | Implemented | 16 |
| `crates/decide` | Offline `LocalDecider` (anchored to gate irreversible categories, scores `context` only) and `FakeDecider` | Implemented | 3 |
| `crates/privacy` | Secret scrubber, typed-text redactor, Windows Credential Manager wrapper (write-only UI API, DPAPI local persistence, volatile wipe), vault occlusion math, Private-mode PID-reuse checks, fail-closed `consent.json` tracking (`OllamaLocality`, recipients, host/port binding) | Implemented | 21 (+1 ignored) |
| `crates/providers` | Zero-SDK streaming adapters (`OpenAI`, `Anthropic`, `Gemini`, `OpenRouter` ZDR, `Vercel AI Gateway` ZDR, `DeepSeek`, `Ollama` NDJSON + `/api/tags` locality lookup, `LM Studio`, `vLLM`, reusable `OpenAiCompatProvider`, `FakeProvider`), origin-bound keys (`KeyOrigin`), hardened `http`/`sse` helpers, offline-safe `smoke` example | Implemented | 42 |
| `crates/storage` | Bundled WAL SQLite `TaskStore` (monotonic IDs, pruning on insert/status, schema-version guard, pre-write redaction), 6+1 clocks, notes, fenced memory, safe UIA routines, telemetry, catalog, `dry_text` example | Implemented | 18 |
| `crates/brain` | `StreamGuard` (attempt/sequence deduplication & gap detection), fail-closed dry-run pipeline, runnable `dry_run` example | Implemented | 5 |
| `crates/win-backend` | Offline backend fakes (`Capture`/`Ax`/`Input`/`Hook`), Win32 `enumerate_windows()` + Private-mode filter + PID-reuse guard, GDI `BitBlt`/`PrintWindow` capture w/ `helldive_privacy::occlusion` reconciliation + conservative downscale + BMP24 encode, `EnumChildWindows` UIA snapshots w/ `ES_PASSWORD` & sensitive-window exclusion + layer ordering, `Background` (`PostMessageW`) + `Drive` (tagged `SendInput`, 15 ms pacing, LIFO release) executor, `Esc×2`/PTT/takeover state machines, dedicated-thread `WH_KEYBOARD_LL`/`WH_MOUSE_LL` hook backend *(optional `windows` COM WGC/UIA upgrade later)* | Implemented (Win32 GDI) | 13 |
| `crates/audio` | Pure-Rust PCM16 mono resampler, energy VAD (empty-frame safe, adaptive steady-hum escape, cough rejection), transcript cleanup (tag stripping, filler vs EN/ES/FR/AR/HI stop commands, ISO 639-1 normalization, `--voice-file` exit codes `0`/`1`/`3`), dyn-compatible `AudioInput`/`AudioOutput`/`SttBackend` traits, offline fakes, `SttFallbackChain` *(optional `cpal`/`ort` drivers later)* | Implemented (pure Rust) | 7 |
| `crates/fixture` | Pure Win32 E2E test app (`helldive-fixture.exe`: Name, masked Password canary, Submit, Delete confirmation dialog, 40-item ListBox, headless `--self-test`) | Implemented | 1 |
| `apps/desktop` | Tauri v2 + SolidJS + TypeScript + Tailwind CSS v4 shell (`HellDive.exe`) with `Win32CredentialStore`, strict atomic IPC & endpoint URL validation (root-origin local defaults, URL-aware consent), live `list_windows`, graceful `Win32HookBackend` startup & `helldive://hook-event` wiring (`release_all_win32` on stop/hook failure, 7-item readiness checks), virtual-screen multi-monitor overlay sizing, `autostart`, `readiness.json`, rotating scrubbed `brain.log`, DPI helper, overlay draw limits & 60 fps benchmark, keyboard/ARIA pass, free-placed floating dot with 420 ms Genie animation & native drag, and verified WiX MSI + NSIS installers | Implemented (P4↔P2 wired) | 12 + Build + Clippy |

## Repository Structure

```text
HellDive/
├── .github/
│   ├── workflows/                 # ci.yml, codeql.yml, scorecard.yml, release.yml
│   ├── ISSUE_TEMPLATE/            # bug, safety false-negative, feature forms
│   ├── CODEOWNERS                 # Starter team ownership template
│   ├── dependabot.yml             # Weekly grouped cargo/npm/actions updates
│   └── pull_request_template.md
├── apps/
│   └── desktop/
│       ├── public/
│       │   ├── cursors/           # 1x/2x HiDPI cursor assets (GPL-3.0, see ATTRIBUTION.txt)
│       │   ├── fonts/             # Bundled JetBrains Mono fallback (SIL OFL 1.1)
│       │   └── helldive-mark.svg  # Clean-room dot/ring companion mark (Apache-2.0)
│       ├── src/
│       │   ├── confirm/           # Floating non-activating confirmation capsule
│       │   ├── dot/               # Free-placed floating dot & 420 ms Genie shell
│       │   ├── history/           # Day-grouped history + 6-clock timing breakdown
│       │   ├── onboarding/        # 5-step setup flow with disclosure & readiness checks
│       │   ├── overlay/           # Click-through annotation & companion overlay
│       │   ├── popover/           # Compact tray popover (ask, modes, Live, timeline)
│       │   ├── preview/           # Browser preview studio (?window=preview)
│       │   ├── settings/          # 7-pane settings window
│       │   ├── shared/            # IPC bridge, types, primitives, HellDiveMark
│       │   └── styles/            # Design tokens, Win11 font stack, cursor bindings
│       └── src-tauri/             # Separate Cargo workspace for Tauri v2 shell & Win32 styles
├── crates/
│   ├── audio/
│   ├── brain/
│   ├── config/
│   ├── decide/
│   ├── fixture/
│   ├── gate/
│   ├── lines/
│   ├── privacy/
│   ├── protocol/
│   ├── providers/
│   ├── storage/
│   └── win-backend/
├── docs/                          # Landing page, privacy matrix, llms.txt, install.ps1
├── scripts/
│   ├── ci/                        # repo_checks.py, release_checks.py
│   └── gen_licenses.py            # Reproducible THIRD_PARTY_NOTICES.md generator
├── Cargo.toml                     # Root Rust workspace (edition 2024, locked deps)
├── deny.toml                      # Dependency license/advisory policy
├── HELLDIVE_PLAN.md               # Master engineering, safety, CI/CD, and launch plan
├── TEAM_SPLIT.md                  # 4-person ownership split and milestone matrix
├── THIRD_PARTY_NOTICES.md         # Lockfile & bundled-asset license inventory
├── LICENSE                        # Apache-2.0
├── NOTICE                         # Project attribution
└── rust-toolchain.toml            # Pinned Rust 1.100.1 (x86_64-pc-windows-msvc)
```

## Development Setup

### Prerequisites (Windows `x86_64`)

- **Windows 10 (2004+)** or **Windows 11** (`x86_64`)
- **Visual Studio 2022 Build Tools** with the `Desktop development with C++` (`VCTools`) workload and Windows 10/11 SDK
- **Rust `1.100.1`** (`x86_64-pc-windows-msvc`) with `clippy` and `rustfmt` (pinned via `rust-toolchain.toml`)
- **Node.js** (LTS / current) and **npm**
- **WebView2 Runtime** (pre-installed on Windows 11)

### Verify the Rust Workspace

```powershell
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace

# Optional offline examples
cargo run --locked -p helldive-config --example config_demo
cargo run --locked -p helldive-storage --example dry_text
cargo run --locked -p helldive-brain --example dry_run
cargo run --locked -p helldive-providers --example smoke -- fake demo
```

### Run or Build the Desktop UI

```powershell
cd apps/desktop
npm ci

# Browser preview studio with mock IPC (http://localhost:1420)
npm run dev

# Typecheck + production frontend build
npm run build
```

### Check the Tauri v2 Shell

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

The desktop shell is configured in [tauri.conf.json](./apps/desktop/src-tauri/tauri.conf.json) with strict CSP (`default-src 'self'; font-src 'self'`), least-privilege per-window capabilities, single-instance locking, system tray integration, and both **WiX MSI** and **NSIS** Windows installer targets.

## Typography & Third-Party Assets

- **Fonts:** Uses native Windows 11 fonts (`Segoe UI Variable Text` / `Segoe UI Variable Display` for UI and `Cascadia Mono` for monospace tokens). Four `JetBrains Mono` `.woff2` weights are bundled locally as a fallback for older Windows 10 systems under the **SIL Open Font License 1.1** ([OFL.txt](./apps/desktop/public/fonts/OFL.txt)).
- **App & Companion Mark:** Original clean-room dot/ring vector and raster icons (`apps/desktop/public/helldive-mark.svg`, `apps/desktop/src-tauri/icons/`) under **Apache-2.0**.
- **In-App Cursors:** Rasterized 1×/2× HiDPI cursor PNGs in `apps/desktop/public/cursors/` are derived from [ful1e5/Google_Cursor](https://github.com/ful1e5/Google_Cursor) and remain separately licensed under **GPL-3.0** — see [ATTRIBUTION.txt](./apps/desktop/public/cursors/ATTRIBUTION.txt) and [LICENSE-GPL3.txt](./apps/desktop/public/cursors/LICENSE-GPL3.txt).
- **Dependency & Asset Inventory:** Full lockfile and bundled-asset license inventory is maintained in [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) and regenerated via `python scripts/gen_licenses.py`.

## Planning & Team Docs

- [HELLDIVE_PLAN.md](./HELLDIVE_PLAN.md) — Full architecture, safety, voice, capture, UI, installer (WiX MSI + NSIS), CI/CD, and release plan.
- [TEAM_SPLIT.md](./TEAM_SPLIT.md) — 4-person ownership split, parallel M0–M5 milestone schedule, integration rules, and starter `CODEOWNERS`.

## Contributing

Keep PRs scoped to a branch (`p1/*`–`p4/*`), pin exact dependency versions (`--locked`), preserve existing author commits, and pass these checks before opening a PR:

- `cargo fmt --all --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --locked --workspace`
- `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace`
- `python scripts/ci/repo_checks.py`
- `npm run build` (inside `apps/desktop` when touching UI code)
- `cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings` (when touching Tauri shell code)

## License

HellDive source code is licensed under the **Apache License, Version 2.0** — see [LICENSE](./LICENSE) and [NOTICE](./NOTICE). Bundled font and cursor assets retain their respective licenses noted above.
