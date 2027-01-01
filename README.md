<div align="center">
  <img src="apps/desktop/public/helldive-mark.svg" alt="HellDive" width="76" height="76" />
  <h1>HellDive</h1>
  <p><strong>Your Windows desktop, controlled safely — with any model or none at all.</strong></p>
  <p>Clean-room, open-source, pure Rust desktop agent built exclusively for Windows 10 &amp; Windows 11.<br />Tauri v2 shell · SolidJS UI · Fail-closed safety gate · Zero Python · Zero telemetry.</p>
  <p>
    <img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20x64-111315?style=flat-square&logo=windows&logoColor=22c55e" alt="Windows 10/11 x64" />
    <img src="https://img.shields.io/badge/rust-1.100.1-111315?style=flat-square&logo=rust&logoColor=22c55e" alt="Rust 1.100.1" />
    <img src="https://img.shields.io/badge/shell-Tauri%20v2-111315?style=flat-square&logo=tauri&logoColor=22c55e" alt="Tauri v2" />
    <img src="https://img.shields.io/badge/tests-298%20passing-111315?style=flat-square&color=22c55e" alt="298 default tests passing" />
    <img src="https://img.shields.io/badge/telemetry-none-111315?style=flat-square&color=16a34a" alt="Zero telemetry" />
    <img src="https://img.shields.io/badge/license-Apache--2.0-22c55e?style=flat-square" alt="Apache-2.0" />
  </p>
  <p>
    <a href="#why-helldive">Why HellDive</a> ·
    <a href="#architecture">Architecture</a> ·
    <a href="#security--privacy-guarantees">Safety &amp; Privacy</a> ·
    <a href="#supported-models">Models</a> ·
    <a href="#quick-start">Quick Start</a> ·
    <a href="#project-status">Status</a> ·
    <a href="#roadmap--contributing">Contributing</a>
  </p>
</div>

---

HellDive is an open-source, model-agnostic Windows alternative to proprietary desktop agents. It pairs a **pure Rust core** (no bundled Python runtime, no heavy cross-platform bloat) with a lightweight **Tauri v2 + SolidJS** interface — built so you can read every line of its safety boundary, keep secrets off frames and logs, and choose exactly where your data goes.

| | |
| :--- | :--- |
| **Native Target** | Windows 10 (2004+) &amp; Windows 11 (`x86_64`) — zero macOS/Linux abstraction weight |
| **Footprint** | Pure Rust workspace + Tauri v2 / WebView2 (`~5.82 MiB` WiX MSI · `~4.55 MiB` NSIS LTO builds) |
| **Safety Posture** | Pure zero-I/O Layer 1–4 gate, monotonic `Deny > Ask > Allow`, fail-closed on every error |
| **Privacy Default** | Zero telemetry, write-only Windows Credential Manager keys, `WDA_EXCLUDEFROMCAPTURE` UI |

> **Transparent development status (`v0.1.0` pre-release):** All **16 core Rust crates** (`277` default passing tests + `2` ignored: real Win32 `helldive-fixture.exe` E2E & opt-in live CredMan), the **Tauri v2 desktop shell** (`18` Rust tests), and **frontend tests** (`3` `node --test` tests — **298 default passing**) build cleanly with `--locked`, `clippy -D warnings`, and zero rustdoc warnings. Shipped across the workspace: `protocol/helldive-protocol.v1.json`, `crates/server` (loopback mutual-HMAC `owner_hello` session server + Bearer MCP HTTP/stdio), `crates/cli` (`bench`, `mcp`, `serve`, `speech-model`, `update`, decider wiring), `crates/decide` (`LocalDecider`, `StructuredDecider`, `GeminiDecider`, benchmark harness), offline-ready `crates/live` and `crates/point` guardrail crates, `DrawLimiter` + `private_mode` parser propagation + `ActionKind::HoldKey`/`Open` + `keepLocal`/`onlyNamedHosted` settings wiring, native `windows` COM (`WIC-JPEG`, `WGC/D3D11`, `IUIAutomationCacheRequest`), Per-Monitor DPI v2 + `WM_DISPLAYCHANGE`, `cpal` WASAPI, `ort` ONNX STT, and `tauri-plugin-updater`. Live vendor WebSocket transports for `live`/`point`, LLVM/CMake for `--features whisper`, live risky/error hosted-decider API checks, and Authenticode signing/release launch remain ahead — see [Project Status](#project-status) and [HELLDIVE_PLAN.md](./HELLDIVE_PLAN.md).

---

## Why HellDive

Most desktop agents ask you to trust a black box with full control of your mouse, keyboard, and screen. HellDive is engineered for people who actually inspect what they run.

- **Built natively for Windows — no Python runtime.** Everything from window discovery, privacy masking, and `SendInput` pacing to the safety gate and SQLite history runs in one memory-safe Rust workspace pinned to `rustc 1.100.1` (`edition = "2024"`, exact `=x.y.z` lockfile pins).
- **Bring any model — or stay 100% offline.** Use OpenAI, Anthropic, Gemini, OpenRouter (ZDR), Vercel AI Gateway (ZDR), or DeepSeek with origin-bound keys; run local models through Ollama, LM Studio, or vLLM; or launch offline **Demo** mode with no key and no network.
- **Safety that fails closed, never open.** Every action is parsed and checked by a deterministic, zero-I/O safety gate before execution. Malformed lines, regex backtrack limits, unreadable process names, missing timestamps, and invalid risk scores never allow an action.
- **Passwords and vaults stay yours.** Password managers and Windows Credential Manager are masked out with before-and-after Z-order reconciliation. `ES_PASSWORD` controls are never read and both `name` and `value` are scrubbed before snapshots leave the Win32 layer.
- **Four execution modes, including zero-click Guide ink.** Plan safely in **Dry-run**, annotate on-screen in **Guide**, act inside a scoped target window in **Background**, or explicitly opt in to **Drive** mode with real cursor movement and instant human takeover.
- **A desktop UI that stays out of your way.** A free-placed floating dot expands via a 420 ms Genie animation into a compact tray popover. Its click-through overlay spans your full virtual screen across monitors and excludes itself from screen captures via `WDA_EXCLUDEFROMCAPTURE`.

---

## Execution Modes

| Mode | What It Does | Moves Your Pointer | Requires Opt-In |
| :--- | :--- | :---: | :---: |
| **Dry-run** | Plans steps and shows intended actions with zero clicks or keystrokes. | No | No |
| **Guide** | Draws steps, boxes, arrows, circles, and callouts on screen without clicking. | No | No |
| **Background** | Targets a bound app window (`PostMessageW` with PID-reuse verification). | No | No |
| **Drive** | Uses tagged, paced `SendInput` (`15 ms`/char) with immediate takeover pause. | Yes | **Yes** (Settings + consent) |

> **Global kill switch:** Press **`Esc` twice within 1 second** in *any* mode to halt execution, reset mic state, and release every held key and mouse button in reverse press order (LIFO).

---

## Architecture

```mermaid
flowchart LR
    subgraph OS["Windows 10 / 11 (x86_64)"]
        WIN["Capture & UIA<br/>(win-backend)"]
        HOOK["LL Hooks Thread<br/>(Esc x2 / PTT / Takeover)"]
        APP["Target Windows App"]
    end

    subgraph CORE["Pure Rust Core (16 crates, zero Python)"]
        PROTO["protocol & schema<br/>(traits, bus & >BdI framing)"]
        PRIV["privacy<br/>(occlusion, CredMan, consent)"]
        LINES["lines<br/>(parser, draw & Guide rules)"]
        GATE["gate & decide<br/>(L1-L4 safety & deciders)"]
        BRAIN["brain & storage<br/>(StreamGuard, WAL SQLite)"]
        PROV["providers & audio<br/>(9 adapters, VAD, STT chain)"]
        EDGE["server, cli, live & point<br/>(HMAC loopback, MCP, guardrails)"]
    end

    subgraph UI["Tauri v2 + SolidJS Shell"]
        POP["Floating Dot & Popover<br/>(420 ms Genie)"]
        OV["Click-Through Overlay<br/>(Multi-monitor, WDA excluded)"]
        CONF["Confirm Pill<br/>(WS_EX_NOACTIVATE)"]
    end

    WIN --> PRIV --> BRAIN
    PROV --> LINES --> GATE
    GATE -->|"Allow / Confirmed"| WIN --> APP
    GATE -.->|"Ask"| CONF
    HOOK -.->|"EmergencyStop / HookFailed"| WIN
    HOOK -.->|"helldive://hook-event"| UI
    BRAIN <--> PROTO <--> UI
    BRAIN --> OV
```

Every backend boundary in `crates/protocol` is a dyn-compatible async trait (`CaptureBackend`, `AxBackend`, `InputBackend`, `HookBackend`, `Provider`, `Decider`, `LiveBackend`, `OverlaySink`) with deterministic offline fakes — so core safety, privacy, parsing, and provider logic are tested without touching your live mouse, keyboard, or API keys.

---

## Security & Privacy Guarantees

We designed HellDive around concrete, verifiable invariants rather than vague promises:

- **Target-aware Layer 1–4 safety gate (`crates/gate`):**
  - `CommandContext` (terminals, shells, Run box, `code.exe`, `explorer.exe`, unknown targets): hard-denies destructive Windows and POSIX commands after de-obfuscating carets (``d^el``), PowerShell backticks, intra-word quotes, `%COMSPEC%`, line continuations, colon-attached flags, fullwidth ASCII, and invisible bidi marks. Only an explicit read-only safe list returns `Allow`.
  - `TextApp` (browsers, chat, email): allows normal prose; command-shaped text asks because browsers can host web terminals.
  - `PlainTextEditor` (`notepad.exe`, `wordpad.exe`, `winword.exe`): ordinary prose is never hard-denied; script-shaped commands still ask.
  - **Monotonic verdicts:** `Deny > Ask > Allow`. No downstream layer can downgrade an `Ask` or `Deny`. Always-ask protections (credentials, payments, closing windows, `Shift+Delete`, `Ctrl+Enter`, `Win+X`, `Ctrl+Alt+Del`, repeat sends) hold even when general confirmations are turned off.
  - **ReDoS immunity:** Linear-time `regex` for standard rules and backtrack-capped `fancy-regex` for lookarounds (limit exceeded → fail closed).
- **Screen, vault, and password protection (`crates/privacy` + `crates/win-backend`):**
  - Default blackout list: `1Password.exe`, `Bitwarden.exe`, `KeePassXC.exe`, `KeePass.exe`, `Dashlane.exe`, `LastPass.exe`, `ProtonPass.exe`, `CredentialUIBroker.exe`, and `explorer.exe` titled `Credential Manager` — plus unreadable process names (fail closed).
  - Window snapshots are checked **before and after** frame grab (`reconcile_before_after`); uncertain bounds drop the frame outright.
  - Private mode rejects multi-program hosts (`WindowsTerminal.exe`, `ApplicationFrameHost.exe`) and checks `(pid, creation_time)` to catch PID reuse before posting background input.
  - `ES_PASSWORD` controls are never queried with `GetWindowTextW`, and `sanitize_ax_snapshot` replaces both `name` and `value` if flagged as a password.
- **Zero-leak credentials & logging:**
  - API keys are **write-only** across Tauri IPC, stored via Windows Credential Manager (`CredWriteW` / `CredDeleteW`) with DPAPI local fallback and volatile wipe.
  - `WireCommand` redacts `type`/`write` payloads and base64 blobs in `Debug`; `MediaFrame` caps payloads at `16 MiB` and summarizes bytes as `[N bytes]`.
  - Diagnostic logs rotate at `1 MiB × 3` in `%LOCALAPPDATA%\HellDive\logs\brain.log`, scrubbing secrets and flattening control characters on both write and tail read.
  - Hosted providers are blocked until privacy disclosure is accepted (`consent.json` tracks recipients, host/port binding, and Ollama `/api/tags` locality).
- **Anti-type-ahead confirmation & fail-stopped hooks:**
  - Confirmation pills use `WS_EX_NOACTIVATE` with a `350 ms` arming delay and no `Enter`-to-approve shortcut.
  - Dedicated-thread `WH_KEYBOARD_LL` + `WH_MOUSE_LL` hooks ignore synthetic events stamped with `HELLDIVE_EVENT_TAG`. If `GetMessageW` ever fails (`-1`), the hook thread emits `HookFailed`, stops execution, and releases held inputs.

Read the full data-flow breakdown in [docs/what-leaves-your-computer.md](./docs/what-leaves-your-computer.md).

---

## Supported Models

Every HTTP provider adapter in `crates/providers` is built directly on `reqwest` + custom SSE/NDJSON parsers (no heavyweight vendor SDKs), with **origin-bound keys (`KeyOrigin`)**, redirect refusal, strict URL validation (blocking `?`, `#`, userinfo, malformed IPv6, bad ports, and non-loopback cleartext), and scrubbed error bodies.

| Tier | Provider | Default Endpoint / Mode | Key Handling & Privacy |
| :--- | :--- | :--- | :--- |
| **Offline** | `demo` | In-process scripted planner | No key, no network |
| **Local / Self-hosted** | `ollama` | `http://127.0.0.1:11434` (NDJSON) | No key required; `/api/tags` locality check detects cloud-aliased tags |
| **Local / Self-hosted** | `lmstudio` | `http://127.0.0.1:1234` | No key required; loopback stays local; remote URLs require HTTPS + consent |
| **Local / Self-hosted** | `vllm` | `http://127.0.0.1:8000` | No key required; supports `reasoning_effort` |
| **Cloud** | `openrouter` | OpenRouter API | Credential Manager; ZDR routing + upstream vendor tracking |
| **Cloud** | `vercel` | Vercel AI Gateway | Credential Manager; ZDR + `disallowPromptTraining` + recipient tracking |
| **Cloud** | `openai` | Responses API | Credential Manager; `"store": false` |
| **Cloud** | `anthropic` | Messages API (`claude:` alias) | Credential Manager; fixed official origin |
| **Cloud** | `gemini` | Gemini API (`google:` alias) | Credential Manager; `"store": false` |
| **Cloud** | `deepseek` | Chat Completions | Credential Manager; fixed origin, vision opt-in |

> Local URLs stay on root origins (`:11434`, `:1234`, `:8000`) because adapters append their own API routes. Moving `ollama`, `lmstudio`, or `vllm` to a non-loopback HTTPS host automatically switches consent checks to cloud mode.

---

## Project Status

All counts below are from the latest verified default run (**`298` default passing tests: `277` core workspace + `18` desktop + `3` frontend; plus `2` ignored: live CredMan & real Win32 `fixture_e2e`**):

| Component | Purpose | Status | Unit Tests |
| :--- | :--- | :--- | :---: |
| `crates/protocol` | Wire envelopes, `InProcessBus`, `>BdI` binary media codec (`16 MiB` cap), dyn-compatible async traits, `schema_sync` vs `protocol/helldive-protocol.v1.json` | Implemented | 23 |
| `crates/config` | Layered TOML/env/CLI config (BOM-safe, bounded read), untrusted CWD blocklist, URL guard | Implemented | 7 |
| `crates/lines` | Streaming parser w/ `private_mode`, `Pixels`/`Norm1000` coords, 14-primitive draw spec, `DrawLimiter`, `GUIDE_VERBS` & `InstantCommand` allowlists, IANA TLD URL check | Implemented | 31 |
| `crates/gate` | Pure zero-I/O L1–L4 gate (shared alias/invisible tables, raw safe-command allowlist, payment/backout hardening), hash-only repeat-send guard, fast-path tier, ReDoS caps | Implemented | 25 |
| `crates/decide` | Offline `LocalDecider`, `StructuredDecider`, `GeminiDecider`, `FakeDecider`, and local benchmark harness | Implemented *(hosted live checks pending)* | 20 |
| `crates/privacy` | Secret/typed-text redactors, `Win32CredentialStore`, vault occlusion math, PID-reuse checks, `consent.json`, unified `check_egress` policy gate | Implemented | 27 (+1 ignored) |
| `crates/providers` | 9 streaming adapters + `OpenAiCompatProvider`, `KeyOrigin` (incl. keyed Ollama), SSE/NDJSON hardening, Ollama locality lookup, redirect refusal | Implemented | 44 |
| `crates/storage` | Bundled WAL SQLite `TaskStore`, 6+1 clocks, app notes, fenced memory, safe UIA routines, telemetry, catalog | Implemented | 18 |
| `crates/brain` | `StreamGuard`, Phase 6 `run_session_async` planner loop, `DrawLimiter`, `ActionKind::HoldKey`/`Open`, `evaluate_with_context`, `check_instant_command_safety`, `FrameRing`, `LoopGuards`, `ActingLock` | Implemented | 29 |
| `crates/win-backend` | Window discovery, Per-Monitor DPI v2, `DisplayChangeWatcher`, `check_stale_target`, `uipi_warning`, WIC-JPEG + WGC/D3D11 + GDI fallback, COM `IUIAutomationCacheRequest`, 6 Background patterns, browser password-focus probe, RichEdit preference, `Esc×2`/PTT/takeover hooks | Implemented *(COM + GDI + E2E)* | 20 (+1 ignored E2E) |
| `crates/audio` | PCM16 resampler, adaptive `EnergyVad`, tag/filler/stop cleanup, ISO 639-1 norm, `SttFallbackChain`, local model catalog + SHA-256, `cloud-stt`, `wav_fixtures`, loopback `whisper-local`, `SilentMicWatchdog`, `TtsBackend`, optional `wasapi`/`onnx`/`whisper` features | Implemented *(optional drivers)* | 15 |
| `crates/server` | Loopback `OwnerSessionGate` mutual-HMAC `owner_hello` session server (`1 MiB` cap) + Bearer-authenticated MCP HTTP/stdio server | Implemented | 8 |
| `crates/cli` | `helldive` CLI: `bench`, `mcp` (`--stdio`/`--http`, fail-closed `CliMcpBackend`), `serve`, `speech-model install\|remove`, `update`, decider wiring | Implemented | 7 |
| `crates/live` | Offline Live-mode traits, `same_vendor_fallback`, UIA-first grounding resolution, `FakeLiveBackend` | Offline guardrails *(no live WS yet)* | 1 |
| `crates/point` | Offline pointer-lane config, `wss://`/loopback URL validator, `GuardBox` & press/time caps, `FakePointerBackend` | Offline guardrails *(no live WS yet)* | 1 |
| `crates/fixture` | Pure Win32 E2E test target (`helldive-fixture.exe`, masked password canary, delete dialog, 40-item listbox, `--self-test`) | Implemented | 1 |
| `apps/desktop` | Tauri v2 + SolidJS + Tailwind CSS v4 shell: 5 windows, bare 44 px floating dot w/ 22-slice 420 ms Genie, obsidian-glass popover/settings (`780×560` fixed)/onboarding/history/confirm, DPI v2 + `WM_DISPLAYCHANGE`, `keepLocal`/`onlyNamedHosted` `check_egress` wiring, live `submit_task` -> `run_session_async`, real `ConfirmPill`, SQLite `history`, disk `consent.json`, bounded `settings.json`, `tauri-plugin-updater`, `node --test` | Implemented *(live WGC/WIC-JPEG + updater)* | 18 + 3 JS |

**What's next (kept honest — not claimed done):**
- Live vendor WebSocket transports for `crates/live` and `crates/point`, live UIA element metadata & outgoing-message hash recording into `SendHistory`, and enabling live OS actuation behind `CliMcpBackend` after end-to-end safety review.
- `--features whisper` (`whisper-rs`) requires installing **LLVM (`libclang.dll`)** and **CMake** on the build host; `ort` (`--features onnx`) uses `load-dynamic` and expects `onnxruntime.dll` + model/vocab files at runtime.
- Live risky/error API validation for `GeminiDecider` and `StructuredDecider`, Codex CLI bridge, browser-extension DOM password masking, passphrase-protecting the offline Ed25519 updater key, Authenticode signing, demo GIF/video, publishing `v0.1.0` + WinGet/Scoop, and post-`v1.0` H.264 / `aarch64`.

---

## Quick Start

### Prerequisites (Windows `x86_64`)

- **Windows 10 (2004+)** or **Windows 11** (`x86_64`)
- **Visual Studio 2022 Build Tools** with `Desktop development with C++` (`VCTools`) and the Windows 10/11 SDK
- **Rust `1.100.1`** (`x86_64-pc-windows-msvc`) with `clippy` and `rustfmt` (pinned in [rust-toolchain.toml](./rust-toolchain.toml))
- **Node.js** (LTS) and **npm**
- **WebView2 Runtime** (pre-installed on Windows 11)

### 1. Clone and verify the Rust core

```powershell
git clone https://github.com/isitOmYESITIS/HellDive.git
cd HellDive

cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
```

Try the offline examples (no API key or network needed):

```powershell
cargo run --locked -p helldive-config --example config_demo
cargo run --locked -p helldive-storage --example dry_text
cargo run --locked -p helldive-brain --example dry_run
cargo run --locked -p helldive-providers --example smoke -- fake demo
```

### 2. Preview or build the desktop UI

```powershell
cd apps/desktop
npm ci

# Interactive preview studio with mock IPC (http://localhost:1420)
npm run dev

# Typecheck + production frontend build
npm run build
```

### 3. Verify the Tauri v2 desktop shell

```powershell
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo clippy --locked --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --locked --manifest-path apps/desktop/src-tauri/Cargo.toml
```

The desktop shell is configured in [tauri.conf.json](./apps/desktop/src-tauri/tauri.conf.json) with strict CSP (`default-src 'self'; font-src 'self'`), least-privilege per-window capabilities, single-instance locking, system tray integration, and both **WiX MSI** and **NSIS** installer bundles (`LICENSE`, `NOTICE`, and `THIRD_PARTY_NOTICES.md` included).

---

## Repository Layout

```text
HellDive/
├── .github/
│   ├── workflows/                 # ci.yml, codeql.yml, scorecard.yml, release.yml
│   ├── ISSUE_TEMPLATE/            # bug report, safety false-negative, feature request
│   ├── CODEOWNERS                 # Team ownership mapping
│   ├── dependabot.yml             # Weekly grouped cargo / npm / actions updates
│   └── pull_request_template.md
├── apps/desktop/
│   ├── public/                    # helldive-mark.svg, fallback JetBrains Mono, cursors
│   ├── src/
│   │   ├── confirm/               # Non-activating confirmation capsule
│   │   ├── dot/                   # Free-placed floating dot & 420 ms Genie shell
│   │   ├── history/               # Day-grouped history + 6-clock timing breakdown
│   │   ├── onboarding/            # 5-step setup wizard w/ disclosure & readiness checks
│   │   ├── overlay/               # Click-through multi-monitor ink & companion overlay
│   │   ├── popover/               # Compact tray popover (ask, modes, Live, timeline)
│   │   ├── preview/               # Browser preview studio (?window=preview)
│   │   ├── settings/              # 7-pane settings window
│   │   ├── shared/                # Typed IPC bridge, primitives, HellDiveMark
│   │   └── styles/                # Matte obsidian tokens, Win11 fonts, cursor bindings
│   └── src-tauri/                 # Isolated Tauri v2 workspace & Win32 hardening
├── crates/
│   ├── audio/        ├── decide/   ├── lines/     ├── providers/
│   ├── brain/        ├── fixture/  ├── live/      ├── server/
│   ├── cli/          ├── gate/     ├── point/     ├── storage/
│   ├── config/       ├── privacy/  ├── protocol/  └── win-backend/
├── docs/                          # adr/, landing page, privacy matrix, install.ps1, v0.1.0 notes
├── protocol/                      # helldive-protocol.v1.json wire schema
├── scripts/
│   ├── ci/                        # repo_checks.py, release_checks.py
│   └── gen_licenses.py            # Reproducible THIRD_PARTY_NOTICES.md generator
├── .env.example                   # Environment variable names (zero secrets)
├── Cargo.toml                     # Root workspace (edition 2024, exact =x.y.z pins)
├── CODE_OF_CONDUCT.md             # Contributor covenant
├── CONTRIBUTING.md                # Branch, review, and verification guide
├── deny.toml                      # License, crates.io-only, and advisory policy
├── HELLDIVE_PLAN.md               # Master engineering, safety, CI/CD, and launch plan
├── TEAM_SPLIT.md                  # 4-person ownership split and milestone matrix
├── THIRD_PARTY_NOTICES.md         # Lockfile & bundled-asset license inventory
├── LICENSE                        # Apache-2.0
└── NOTICE                         # Project attribution
```

---

## Supply Chain, CI & Bundled Assets

- **Locked & auditable builds:** Every Rust dependency uses an exact `=x.y.z` pin with `--locked` builds; [deny.toml](./deny.toml) enforces license and advisory policies. Every GitHub Action across all 4 workflows is pinned to a full 40-character commit SHA.
- **Automated checks & security policy:** `.github/workflows/` includes [ci.yml](./.github/workflows/ci.yml) (`persist-credentials: false`, timeouts, `cargo-deny` on Linux), [codeql.yml](./.github/workflows/codeql.yml) (`push` to `main` + weekly schedule), [scorecard.yml](./.github/workflows/scorecard.yml) (`contents: read`), and [release.yml](./.github/workflows/release.yml) paired with [release_checks.py](./scripts/ci/release_checks.py) and [repo_checks.py](./scripts/ci/repo_checks.py). See [SECURITY.md](./SECURITY.md) for private vulnerability reporting (`0` open Code Scanning alerts).
- **Fonts & assets:** UI typography uses native Windows 11 fonts (`Segoe UI Variable`, `Cascadia Mono`). Four local `JetBrains Mono` `.woff2` weights are bundled as a Windows 10 fallback under **SIL OFL 1.1** ([OFL.txt](./apps/desktop/public/fonts/OFL.txt)). The original dot/ring mark is **Apache-2.0**. Bundled 1×/2× HiDPI cursor PNGs in `apps/desktop/public/cursors/` come from [ful1e5/Google_Cursor](https://github.com/ful1e5/Google_Cursor) under **GPL-3.0** ([ATTRIBUTION.txt](./apps/desktop/public/cursors/ATTRIBUTION.txt), [LICENSE-GPL3.txt](./apps/desktop/public/cursors/LICENSE-GPL3.txt)). Full inventory: [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) (`python scripts/gen_licenses.py`).

---

## Roadmap & Contributing

- **Master plan:** [HELLDIVE_PLAN.md](./HELLDIVE_PLAN.md) — full architecture, safety, voice, capture, installer, CI/CD, and post-v1.0 roadmap.
- **Architecture decisions:** [docs/adr/README.md](./docs/adr/README.md) (`ADR-001`–`008`).
- **Team execution:** [TEAM_SPLIT.md](./TEAM_SPLIT.md) — 4-person ownership split and milestone matrix.
- **Contributing & conduct:** [CONTRIBUTING.md](./CONTRIBUTING.md), [CODE_OF_CONDUCT.md](./CODE_OF_CONDUCT.md), and [.env.example](./.env.example).
- **Draft release notes & installer script:** [docs/release-notes/v0.1.0.md](./docs/release-notes/v0.1.0.md) and [docs/install.ps1](./docs/install.ps1) (SHA-256 verified; activates once a `v0.1.0` tag is published).

Pull requests are welcome on scoped branches (`p1/*`–`p4/*`). Keep commits clean, avoid unapproved dependencies, preserve existing author history, and run before opening a PR:

- `cargo fmt --all -- --check`
- `cargo clippy --locked --workspace --all-targets -- -D warnings`
- `cargo test --locked --workspace`
- `RUSTDOCFLAGS="-D warnings" cargo doc --locked --no-deps --workspace`
- `python scripts/ci/repo_checks.py`
- `npm run build` (in `apps/desktop`) &amp; Tauri `clippy`/`test` when touching UI or desktop code

Found a safety gate bypass or false negative? Please open an issue using the [safety false-negative form](./.github/ISSUE_TEMPLATE/safety_false_negative.yml).

## License

HellDive source code is licensed under the **Apache License, Version 2.0** — see [LICENSE](./LICENSE) and [NOTICE](./NOTICE). Bundled font and cursor assets retain their respective licenses noted above.
