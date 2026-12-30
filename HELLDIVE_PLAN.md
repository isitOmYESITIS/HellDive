# HellDive — Master Engineering & Open-Source Launch Plan (Windows-Only · Tauri v2 · Pure Rust · Apache-2.0)

> **Mission:** Build **HellDive** cleanly from scratch as an ultra-fast, open-source, model-agnostic, privacy-first **Windows** alternative to **OpenAI Skydive**.
>
> **Locked Stack Decisions:**
> - **Clean-room build from scratch** — built independently from the ground up with zero copied code
> - **Windows ONLY** — Windows 10 (2004+) & Windows 11 (`x86_64` primary; `aarch64` evaluated post-v1.0). Zero macOS or Linux targets.
> - **Pure Rust Brain + Tauri v2 GUI** — one fast native binary/workspace, in-process Tokio channels between GUI and brain, WebView2 UI, optional loopback WebSocket/MCP for CLI & external agents (no bundled Python runtime!)
> - **License:** **Apache-2.0** (includes explicit patent grant)
>
> **Core promise:** Talk (or type), it sees your screen continuously, acts fast (or guides with on-screen ink without clicking), asks before anything irreversible, keeps passwords and typed secrets out of frames and logs, and runs with any model — cloud, subscription CLI, or 100% local.
>
> **Team execution:** See [TEAM_SPLIT.md](./TEAM_SPLIT.md) for the balanced 4-person ownership split, milestone matrix, integration rules, and starter `CODEOWNERS`.
>
> **Current progress (2026-12-31 · `main`):**
> - **Core Rust crates (11 crates, 171 passing unit tests + 1 opt-in live test):** `protocol` (21), `config` (7), `lines` (30 w/ 14-primitive draw grammar, `DrawLimiter`, and fail-closed `check_guide_command` + `check_guide_instant`), `gate` (16 w/ expanded Hinglish rules), `decide` (3), `privacy` (21 + 1 ignored live CredMan, fail-closed `consent.json` + `OllamaLocality`), `providers` (42 w/ `KeyOrigin` binding, `OpenAiCompatProvider`, DeepSeek, Vercel AI Gateway ZDR, LM Studio, vLLM, Ollama `/api/tags` locality lookup), `storage` (18 w/ bundled WAL SQLite `TaskStore`), `brain` (5, `StreamGuard` + fail-closed dry-run pipeline, clean workspace rustdoc), `win-backend` (7 w/ offline fakes, real Win32 `winlist`, `Esc×2`/PTT/takeover state machines, dedicated-thread `WH_KEYBOARD_LL`/`WH_MOUSE_LL` hooks, `SendInput` pacing & LIFO release), and `fixture` (1, pure Win32 `helldive-fixture.exe` w/ `--self-test`).
> - **Desktop shell (`apps/desktop/src-tauri`, 10 unit tests):** Tauri v2 + SolidJS + Tailwind CSS v4 + `@kobalte/core` + `lucide-solid` (`HellDive.exe`) with 5 windows, per-window capabilities, strict CSP, `WDA_EXCLUDEFROMCAPTURE`, overlay/confirm Win32 styles, tray icon, single-instance lock, real `autostart` wiring, real `Win32CredentialStore` write-only IPC + `delete_api_key`, strict atomic IPC & endpoint URL validation (root-origin local defaults, URL-aware local consent, `vercel`/`lmstudio`/`vllm` UI), `readiness.json`, rotating scrubbed `brain.log` (`1 MiB × 3`), mixed-DPI helper (`dpi.rs`), overlay draw limits & 60 fps benchmark (`drawLimits.ts`), keyboard/ARIA pass, free-placed floating dot with 420 ms Genie animation & native drag (`FloatingDotShell.tsx` + `set_popover_bounds` / `drag_popover_dot`), matte obsidian/graphite theme, Windows 11 font stack, and verified **WiX MSI (5.82 MiB)** + **NSIS (4.55 MiB)** installers bundling `LICENSE`, `NOTICE`, and `THIRD_PARTY_NOTICES.md`.
> - **CI, docs & repo hygiene:** `.github/workflows/ci.yml`, `codeql.yml`, `scorecard.yml`, `dependabot.yml`, starter `CODEOWNERS`, PR/issue templates, `scripts/ci/repo_checks.py`, and `docs/` (`index.html`, `what-leaves-your-computer.md`, `llms.txt`, `sitemap.xml`, SHA-256 `install.ps1`).
> - **Licensing & inventory:** `LICENSE` (Apache-2.0), `NOTICE`, `deny.toml`, `rust-toolchain.toml`, `scripts/gen_licenses.py`, and `THIRD_PARTY_NOTICES.md` (`194` root crates, `425` tauri crates, `199` npm packages, `2` asset groups — flagging bundled `JetBrains Mono` OFL-1.1 and `Google Cursor` GPL-3.0 assets).
> - **Still ahead:** `protocol/helldive-protocol.v1.json`, WGC/D3D11 capture, UIA tree reader, live `Background`/`Drive` input dispatch, `audio`, live `brain` loop, egress allowlist, `server`/`cli`/`mcp`, `release.yml`, and `tauri-plugin-updater`.

---

## Table of Contents

- [1. Product Vision & Locked Decisions](#1-product-vision--locked-decisions)
- [2. Architecture & Cargo/Tauri Workspace Layout](#2-architecture--cargotauri-workspace-layout)
- [3. Milestone Roadmap (M0 -> M5 / v0.1 -> v1.0)](#3-milestone-roadmap-m0---m5--v01---v10)
- [4. Phase 0 — Project Init, Branding, Apache-2.0 Legal & Governance](#4-phase-0--project-init-branding-apache-20-legal--governance)
- [5. Phase 1 — Shared Types, In-Process Bus & Wire Protocol v1](#5-phase-1--shared-types-in-process-bus--wire-protocol-v1)
- [6. Phase 2 — Command Grammar, Streaming Parser, Coordinates & Draw Spec](#6-phase-2--command-grammar-streaming-parser-coordinates--draw-spec)
- [7. Phase 3 — Config, Credential Manager, Storage, Memory, Notes & Routines](#7-phase-3--config-credential-manager-storage-memory-notes--routines)
- [8. Phase 4 — Model Providers, Deciders, Grounding & Pointer Lane](#8-phase-4--model-providers-deciders-grounding--pointer-lane)
- [9. Phase 5 — Windows Capture, UI Automation, Background & Drive Execution](#9-phase-5--windows-capture-ui-automation-background--drive-execution)
- [10. Phase 6 — Planner Loop, Continuous Video Path & Live Mode Engine](#10-phase-6--planner-loop-continuous-video-path--live-mode-engine)
- [11. Phase 7 — Multi-Layer Safety Gate, Privacy, Egress & Kill Switch](#11-phase-7--multi-layer-safety-gate-privacy-egress--kill-switch)
- [12. Phase 8 — Voice & Audio Pipeline (WASAPI, PTT, VAD, Local STT, TTS)](#12-phase-8--voice--audio-pipeline-wasapi-ptt-vad-local-stt-tts)
- [13. Phase 9 — CLI, Loopback Server & MCP Server](#13-phase-9--cli-loopback-server--mcp-server)
- [14. Phase 10 — Tauri v2 Desktop App, Overlay, Companion & Draw Engine](#14-phase-10--tauri-v2-desktop-app-overlay-companion--draw-engine)
- [15. Phase 11 — Signed Auto-Updates (Tauri Updater)](#15-phase-11--signed-auto-updates-tauri-updater)
- [16. Phase 12 — Testing, Fixture App, Offline Harness & Benchmarks](#16-phase-12--testing-fixture-app-offline-harness--benchmarks)
- [17. Phase 13 — Packaging, Installers & Windows Code Signing](#17-phase-13--packaging-installers--windows-code-signing)
- [18. Phase 14 — CI/CD, Supply-Chain Security & Release Automation](#18-phase-14--cicd-supply-chain-security--release-automation)
- [19. Phase 15 — Documentation, Landing Site, Launch & Community](#19-phase-15--documentation-landing-site-launch--community)
- [20. Phase 16 — Post-v1.0 SkyDive-Parity+ Roadmap](#20-phase-16--post-v10-skydive-parity-roadmap)
- [21. Risk Register & Windows-Specific Hard Problems](#21-risk-register--windows-specific-hard-problems)
- [22. Pre-Launch Definition of Done Checklist](#22-pre-launch-definition-of-done-checklist)

---

## 1. Product Vision & Differentiation

| Dimension | OpenAI Skydive | **HellDive (this project)** |
| --- | --- | --- |
| License | Proprietary | **Apache-2.0** (w/ patent grant) |
| Platform focus | macOS & Windows | **Windows-only, first-class native citizen** |
| Runtime & speed | Proprietary | **Pure Rust brain + Tauri v2** (single workspace, in-process channels, zero Python runtime!) |
| GUI & Overlay | ChatGPT desktop app | **Tauri v2 tray, popover, onboarding, companion buddy, confirmation pill & 14-primitive draw layer** |
| Models | OpenAI only | **Any** (OpenAI, Anthropic, Gemini, OpenRouter, Vercel, DeepSeek, Ollama, LM Studio, vLLM, Codex CLI) |
| Voice | Real-time + barge-in | **WASAPI mic + low-level PTT + energy VAD + early STT + local ONNX/Whisper + Live duplex + offline SAPI/WinRT TTS** |
| Screen feed | Continuous video feed | **WGC + D3D11 change-gated JPEG v1 + Media Foundation H.264/video-chunk path for v1.0** |
| Safety & privacy | Proprietary | **Multi-layer gate, password blackout, Private mode, zero telemetry — tailored deeply to Win32 / PowerShell / CMD / UIA / Credential Manager** |
| Extensibility | Closed | **Built-in MCP server (`stdio` + Bearer HTTP) + safe UIA routines + optional Dexter-1 pointer lane** |

### Why Pure Rust + Tauri v2 Wins for Windows-Only HellDive
- No embeddable Python, no `pywin32`, no `pip-audit`, no PSF DLL verification hacks, no `brain-lock-windows.txt`.
- Instant cold start, low idle RAM, single MSI/NSIS installer, direct in-process `tokio::sync` messaging between capture/UIA/brain/UI.
- Full memory safety around input injection (`SendInput`), low-level hooks (`WH_KEYBOARD_LL`/`WH_MOUSE_LL`), and untrusted screen/AX parsing.
- Only trade-off to manage explicitly: local ONNX/Whisper crates (`ort` / `whisper-rs`) require careful prebuilt-binary or CMake setup — handled cleanly in Phase 8 & Phase 13.

---

## 2. Architecture & Cargo/Tauri Workspace Layout

### High-Level In-Process Architecture

```mermaid
flowchart LR
    WGC["WGC + D3D11 Capture<br/>(masked + change-gated)"] --> B
    UIA["UI Automation (UIA)<br/>(target only, IsPassword excluded)"] --> B
    MIC["WASAPI Mic / Text<br/>(PTT, VAD, early STT, Live audio)"] --> D
    D{"Fast Decision Backend<br/>(for me? done? risky? stale?)"} --> B
    B["Rust Planner / Live Engine<br/>(streams 1 command line at a time)"] -->|per-line stream| G
    I["Instant Grammar<br/>(~1 ms, zero model)"] --> G
    G["Multi-Layer Safety Gate<br/>(Win32/PS deny, always-ask, risk, floor, fast-path)"] --> E["Windows Executor<br/>(Dry-run / Background / Drive / Guide)"]
    E --> OS["Target Windows App"]
    OS -->|fresh frame + captured ts| WGC
    B <-->|in-process Tokio bus| UI["Tauri v2 Windows<br/>(Tray / Popover / Onboarding / Settings)"]
    E -->|speculative target + ink| OV["Click-Through Overlay<br/>(Companion + 14 Draw Primitives + Confirm Pill)"]
    K["WH_KEYBOARD_LL / WH_MOUSE_LL<br/>(Esc×2, PTT hold/release, Takeover)"] -.->|halt + release held| E
    MCP["MCP Clients / CLI<br/>(stdio / loopback Bearer HTTP / WS)"] <--> B
```

### Target Repository Layout

```text
helldive/
├── Cargo.toml                     # Root workspace (every dep pinned `=x.y.z`, `--locked`)
├── Cargo.lock
├── deny.toml                      # cargo-deny: RustSec, Apache-2.0-compatible licenses, crates.io only
├── rustfmt.toml
├── clippy.toml
├── crates/
│   ├── protocol/                  # Wire envelopes, media framing, JSON Schema validation, event bus types
│   ├── config/                    # Layered TOML/env/CLI config, URL guard, untrusted CWD guard, BOM-safe
│   ├── lines/                     # Command grammar, lenient streaming LineParser, instant cmds, draw, links, TLDs
│   ├── gate/                      # Multi-layer safety gate (POSIX + Win32/PS/CMD de-obfuscation, ReDoS guard, floor, fast-path)
│   ├── privacy/                   # Secret scrubber, typed-text redactor, password-manager occlusion math, Private mode owner check
│   ├── storage/                   # SQLite TaskStore (rusqlite), app-notes, memory, safe UIA routines, local JSONL telemetry & 6 clocks
│   ├── providers/                 # Zero-SDK reqwest/tungstenite adapters (OpenAI, Anthropic, Gemini, OpenRouter, Vercel, DeepSeek, Ollama/LMStudio/vLLM, Codex CLI, Fake)
│   ├── decide/                    # Decision backends (OpenAI, Gemini, Jev/TypeSafe, Nemotron, Structured, Local heuristic w/ Hinglish+negation, Fake)
│   ├── live/                      # Live realtime engine (Gemini Live, Gemini Duplex, OpenAI Realtime, Qwen Omni, Grounder resolver, Fake)
│   ├── point/                     # Optional Dexter-1 pointer lane (ws + rmp-serde msgpack)
│   ├── audio/                     # WASAPI capture/playback (cpal/windows), energy VAD, early STT, cloud STT, whisper-local, ONNX local STT, SAPI/WinRT TTS
│   ├── win-backend/               # WGC + D3D11 + WIC JPEG, UIA single-cache, Background msg/pattern act, Drive SendInput paced, WH_KEYBOARD_LL/WH_MOUSE_LL, DPI v2, winlist, fakes
│   ├── brain/                     # Planner loop, StreamGuard, Live orchestrator, acting mutex/lock, frame ring, clock, catalog, model picker, doctor
│   ├── server/                    # Optional loopback WebSocket (/v1/session) + owner HMAC handshake + MCP server (stdio + loopback Bearer HTTP)
│   ├── cli/                       # `helldive` CLI binary (run, doctor, models, replay, bench, serve, speech-model, mcp, notes, update)
│   └── fixture/                   # `helldive-fixture` Win32 test app (Name, Password w/ secret, Button, Dialog, Scroll list)
├── apps/
│   └── desktop/                   # Tauri v2 Desktop App
│       ├── package.json           # Exact pinned versions + lockfile (`pnpm-lock.yaml` or `package-lock.json`)
│       ├── vite.config.ts
│       ├── tsconfig.json
│       ├── src/                   # SolidJS + TypeScript + Tailwind CSS v4 (no VDOM, tiny RAM footprint)
│       │   ├── popover/           # Main tray popover (ask field, 4-mode switch, Live toggle, task steps)
│       │   ├── onboarding/        # "See it work first", model/agent pick, disclosure, voice, dry run
│       │   ├── settings/          # Models, Voice, Privacy, Safety, Shortcuts, Advanced/MCP, Updates
│       │   ├── history/           # Searchable, redacted task history + Replay
│       │   ├── overlay/           # Transparent click-through companion (7 states) + 14 draw primitives + answer card
│       │   ├── confirm/           # Anti-type-ahead confirmation pill (countdown, Cancel, Now)
│       │   └── shared/            # Design system, icons, typed Tauri IPC client, a11y
│       └── src-tauri/
│           ├── Cargo.toml
│           ├── tauri.conf.json    # Strict CSP, updater config, tray, multi-window, NSIS/WiX bundle config
│           ├── capabilities/      # Least-privilege v2 capabilities PER WINDOW (overlay != settings!)
│           ├── permissions/
│           ├── icons/             # icon.ico, tray icons, Store/installer art
│           └── src/               # Thin Tauri bridge: commands, events, Credential Manager, overlay Win32 styles, tray, updater
├── protocol/
│   ├── helldive-protocol.v1.json  # JSON Schema Draft 2020-12 (single source of truth for WS/CLI/docs)
│   └── README.md
├── benchmarks/                    # Raw JSON runs (simulator vs real-model strictly tagged)
├── tests/
│   ├── fixtures/                  # WAV voice fixtures, gate replay JSON, backtracking cases, lines parity JSON, synthetic frames
│   └── e2e/                       # Windows desktop E2E (against helldive-fixture) + Tauri WebDriver tests
├── scripts/
│   ├── bench_speed.ps1 / .rs      # Offline speed & VAD benchmark runners
│   ├── bench_report.rs / .py      # Renders BENCHMARKS.md strictly from raw JSON
│   ├── check_msi.py / .ps1        # Installer table, import, silent install/uninstall verification
│   └── ci/                        # Gate checks: leak scan, conflict markers, workflow policy, version sync, tool pins
├── assets/                        # Brand logos (light/dark), icon sources, demo GIFs, architecture diagrams
├── docs/                          # Static site, ADRs, release-notes/, privacy page, llms.txt, sitemap.xml
├── .github/
│   ├── workflows/                 # ci.yml, codeql.yml, release.yml, scorecard.yml
│   ├── ISSUE_TEMPLATE/
│   ├── pull_request_template.md
│   ├── dependabot.yml
│   └── CODEOWNERS
├── BENCHMARKS.md                  # Auto-generated; never edit by hand
├── CONTRIBUTING.md
├── CODE_OF_CONDUCT.md
├── SECURITY.md
├── LICENSE                        # Apache-2.0
├── NOTICE                         # Apache-2.0 attribution file
└── README.md
```

---

## 3. Milestone Roadmap (M0 -> M5 / v0.1 -> v1.0)

| Milestone | Scope | Exit Criteria |
| --- | --- | --- |
| **M0 — Foundation** | Phase 0, repo scaffold, Cargo workspace, Apache-2.0 files, CI skeleton (lint/audit/gitleaks/workflows/leak-scan) | `cargo check --workspace --locked`, `cargo clippy -D warnings`, CI green on `windows-latest` |
| **M1 — Headless Windows CLI (`v0.1.0`)** | Phases 1–5 (core), 7 (safety v1), 9 (`run`, `doctor`, `replay`) | Offline tests green; real Windows `helldive run` dry-run + confirmed `--live` + Background on `helldive-fixture`; Esc×2 stops reliably |
| **M2 — Tauri v2 App, Overlay & Companion (`v0.2.0`)** | Phase 10 (tray, popover, onboarding w/ "See it work first", disclosure, Credential Manager, settings, history, companion buddy, confirmation pill, 14-primitive draw layer + Guide mode) | Fresh Windows 10/11 user installs MSI/NSIS, completes onboarding, runs Dry-run, Background, Drive (with consent pill), and Guide ink |
| **M3 — Voice, On-Device STT & MCP (`v0.3.0`)** | Phase 8 (WASAPI, low-level PTT, VAD, early STT, cloud + `whisper-local` + ONNX local STT, SAPI/WinRT TTS off-by-default), Phase 9 (full CLI + `helldive mcp` stdio/Bearer HTTP), Routines, Memory, Per-app notes | Hold `Ctrl+Space`, speak command, instant scroll ~25 ms, multi-step voice task works, MCP works from Cursor/Claude Code/Codex |
| **M4 — Live Mode, Updates, Benchmarks & Public Launch (`v0.4.0`)** | Live mode (Gemini Live + duplex + verified OpenAI Realtime), Dexter-1 pointer lane, Phase 11 (Tauri Ed25519 updater), Phase 12 (benchmarks + real-model safety picks), Phases 13–15 (signed/verified installer, CodeQL, Scorecard, site & launch) | Real-model benchmark table published (100% safety required for defaults); updater E2E passes; draft release promoted to public |
| **M5 — SkyDive-Parity+ (`v1.0.0`)** | Phase 16 (Media Foundation H.264 continuous video stream, Authenticode signing, WinGet + Scoop, optional browser extension for DOM password masking, remote `wss://` brain, `aarch64` eval) | Zero SmartScreen friction; continuous video-feed mode benchmarked; WinGet & Scoop live |

---

## 4. Phase 0 — Project Init, Branding, Apache-2.0 Legal & Governance

- [ ] **Lock brand & Windows identifiers (decide once):**
  - [x] Product name: `HellDive`, CLI: `helldive.exe`, App: `HellDive.exe`, Test fixture: `helldive-fixture.exe`
  - [ ] Config path: `%APPDATA%\HellDive\config.toml` (also support `%USERPROFILE%\.config\helldive\config.toml` and untrusted CWD `.\helldive.toml`)
  - [ ] Data path: `%LOCALAPPDATA%\HellDive\` (`tasks.sqlite`, `app-notes.json`, `consent.json`, `catalog\`, `logs\`, `runs\`, `models\`)
  - [ ] Env prefix: `HELLDIVE_*`
  - [x] Tauri bundle identifier: `dev.helldive.desktop`
  - [ ] Protocol URN: `urn:helldive:protocol:v1`
  - [ ] WiX UpgradeCode GUID (generate once, store in repo, **never change**)
  - [ ] Named mutex for single-agent lock: `Local\HellDiveActingLock` (plus file lock fallback)
  - [ ] Custom `SendInput` `dwExtraInfo` magic tag (`HELLDIVE_EVENT_TAG`)
  - [ ] GitHub org/repo, official domain, official releases URL
- [x] **Tauri frontend framework (LOCKED — modern + low resource usage):**
  - [x] **SolidJS + TypeScript + Vite + Tailwind CSS v4** (no virtual DOM, ~7 KB runtime, fine-grained updates ideal for transparent 60 fps overlay + voice-reactive rings!)
  - [x] Accessible headless primitives: `@kobalte/core` (keyboard + Windows Narrator a11y with zero bloat) + `lucide-solid` icons
  - [ ] Design language: modern Windows 11 Fluent/Mica-inspired translucent dark & light themes, hairline borders, crisp typography, smooth CSS/WAAPI micro-animations, `prefers-reduced-motion` support *(matte obsidian/graphite dark theme + Win11 native fonts implemented; light/Mica backdrop still pending)*
  - [x] Pin exact package versions + lockfile (`pnpm` or `npm ci`); verify Apache-2.0 license compatibility *(exact npm pins + `apps/desktop/package-lock.json`; see `THIRD_PARTY_NOTICES.md` — bundled cursor PNGs are GPL-3.0 and JetBrains Mono fonts are OFL-1.1)*
- [ ] **Write Architecture Decision Records (`docs/adr/`):**
  - [ ] ADR-001: Pure Rust brain + Tauri v2 (no bundled Python)
  - [ ] ADR-002: Windows-only scope (`x86_64-pc-windows-msvc` primary; `aarch64-pc-windows-msvc` Phase 16)
  - [ ] ADR-003: Overlay rendering strategy — Tauri WebView2 transparent window (`SetIgnoreCursorEvents` + `WDA_EXCLUDEFROMCAPTURE`) vs native Direct2D/DirectComposition fallback if 60 fps ink / hit-test latency falls short
  - [ ] ADR-004: Zero vendor SDKs (thin `reqwest` + `tokio-tungstenite` HTTP/SSE/WS adapters)
  - [ ] ADR-005: Zero remote telemetry (local JSONL only)
  - [ ] ADR-006: Clean-room Apache-2.0 implementation (built independently from scratch)
  - [x] ADR-007: Installer formats — **BOTH WiX MSI and NSIS** (`tauri.conf.json` `targets: ["msi", "nsis"]`; NSIS for fast everyday setup, WiX MSI for enterprise/GPO deployments)
  - [ ] ADR-008: Contribution review policy (maintainer review, offline test mandate, safety-gate review requirement)
- [ ] **Legal & Apache-2.0 hygiene:**
  - [x] Add `LICENSE` (full Apache-2.0 text) + `NOTICE` file
  - [ ] Check trademark/branding distinctness from Arrowhead/Sony's *Helldivers* and OpenAI's *Skydive*
  - [x] Define Apache-2.0-compatible dependency license allowlist in `deny.toml` (`Apache-2.0`, `MIT`, `BSD-2-Clause`, `BSD-3-Clause`, `ISC`, `MPL-2.0`, `Zlib`, `0BSD`, `Unlicense`, `Unicode-3.0`, `CC0-1.0`, `IJG`, `BSL-1.0`) — block `GPL`/`AGPL`/`LGPL` unless reviewed! *(also generated `THIRD_PARTY_NOTICES.md` via `scripts/gen_licenses.py`)*
  - [ ] Document third-party model licenses (NVIDIA Parakeet/Canary CC BY 4.0, OpenAI Whisper weights, optional Dexter-1 Apache-2.0)
- [ ] **Repository scaffolding & governance:**
  - [ ] Configure `main` branch protection (required CI checks, PR review, no force-push)
  - [ ] Create `.github/CODEOWNERS`, `.github/pull_request_template.md`, `.github/ISSUE_TEMPLATE/` (bug w/ sanitized report, safety false-negative, model request, feature) *(starter `.github/CODEOWNERS` added; templates pending)*
  - [ ] Create `CONTRIBUTING.md` (include Windows short `CARGO_TARGET_DIR = "C:\ht"` tip for `LNK1104` 260-char path errors!), `CODE_OF_CONDUCT.md`, `SECURITY.md` (private advisory SLA, exact guarantees & Windows limits)
  - [ ] Create `.gitignore`, `.env.example` (var names only), `.gitleaksignore` *(only `.gitignore` created so far)*
  - [x] Create initial brand assets (HellDive light/dark logo SVG/PNG, Windows multi-size `.ico`, tray status icons, companion cursor art) *(`helldive-mark.svg`, `src-tauri/icons/*.png`, `icon.ico`, and 1×/2× cursor PNGs in `apps/desktop/public/cursors/`)*
- [ ] **Toolchain pinning:**
  - [x] Add `rust-toolchain.toml` pinning exact stable Rust version + `clippy` + `rustfmt` *(`1.100.1`, `x86_64-pc-windows-msvc`)*
  - [ ] Pin Node.js / pnpm version (`.node-version` / `packageManager`)

---

## 5. Phase 1 — Shared Types, In-Process Bus & Wire Protocol v1

- [ ] **Author `protocol/helldive-protocol.v1.json` (JSON Schema Draft 2020-12) & `protocol/README.md`:**
  - [ ] Keep one strict contract used by the in-process Rust bus, loopback WebSocket (`/v1/session`, default `ws://127.0.0.1:8765/v1/session`), CLI headless mode, and tests
  - [ ] Binary media header: 13 bytes big-endian `>BdI` (`kind: u8`, `ts: f64`, `seq: u32`) + LE PCM16 payload:
    - [ ] `1`: `screen_frame` (JPEG)
    - [ ] `2`: `audio_in` (PCM16 24 kHz mono)
    - [ ] `3`: `voice_out` (PCM16 24 kHz mono)
    - [ ] `4`: *(reserved for v1.0)* `video_chunk` (H.264/HEVC/AV1 Annex-B chunk for continuous video-native models)
  - [ ] Modes: `dry-run` (default), `background`, `drive`, `guide`
  - [ ] Capabilities: `ax.query`, `ax.elements`, `live`, `voice.out`, `draw`, `draw.visible`, `routines`
  - [ ] Client errors: `stale_target`, `no_frame_mapping`, `no_target_app`, `off_target_window`, `off_target_element`, `element_disabled`, `background_focus`, `bad_command`, `draw_limit`, `draw_secure_field`, `draw_paused`, `secure_field`, `ax_focus_failed`
  - [ ] `observed.via`: `uia-invoke`, `uia-focus`, `uia-value`, `uia-toggle`, `uia-select`, `uia-expand`, `win-msg`, `sendinput`, `dry-run`, `noop`, `overlay`
  - [ ] **Client -> Brain events** (`additionalProperties: false`): `session.create` (w/ `capture`: `screen|app`, `confirmations`, `app_notes`, `drive_consent`, `owner_nonce`, `owner_proof`), `input.text.append` (`replay`, `routine_only`, `spoken`), `input.audio.end`, `computer.command.results`, `computer.input.nack`, `task.{activate,dismiss,finish}`, `confirm.reply`, `client.state` (`held`, `frontmost_app`, `frontmost_exe`, `pointer`, `drive_consent`, `ax_focus` + `after_cmd`, `frames_held`, `frames_held_since`), `media.frame.meta` (`captured`, `changed_rect`, `region`, `display`, `scale`, `windows`), `live.{start,stop}`, `ax.{result,elements}` (max 150 elements, `layer`, `dialog`, `ancestor`, `help`, `unchanged`, `truncated`), `memory.set` (max 2000), `answer.insert` (max 2000), `draw.event` (`cleared|dismissed|moved|paused|resumed`), `routines.set` (max 32 × 40 steps)
  - [ ] **Brain -> Client events:** `session.created` (`provider`, `decider`, `stt`, `routines`, `voice_local`, `owner_proof`), `computer.label.updated` (`"Listening"` is resting label -> client releases held, displays Listening *only* while mic open), `computer.commands` (`WireCommand`: `ax_only`, `confirmed`, `image` base64 PNG for `copy`), `computer.safety.started` (speculative `target` + `frame_seq`), `computer.safety.finished` (`withdrawn`), `confirm.request` (`countdown_s`), `say`, `task.updated` (`origin`: `user|model`, optional `routine`), `clock.report` (`obs`, `net`, `inf`, `line`, `disp`, `app`, `fb`), `error` (`speech_fallback`, `dry_run_only`, etc.), `live.{state,transcript,activity}`, `ax.query`
  - [ ] Include valid `examples` in every `$defs` entry
- [ ] **Build `crates/protocol/`:**
  - [x] Strongly typed `serde` structs/enums matching `helldive-protocol.v1.json` *(protocol v1 structs implemented; JSON Schema file still pending)*
  - [x] Media frame encode/decode (zero-copy `bytes::Bytes`) *(big-endian `>BdI` codec w/ `16 MiB` payload cap & non-leaking `Debug`; currently slice-based rather than `bytes::Bytes`)*
  - [ ] `InProcessBus` trait (`tokio::sync::mpsc` / `broadcast`) so Tauri skips WS/JSON serialization overhead while external WS clients use the exact same types! *(dyn-compatible async trait seams in `traits.rs`; concrete `InProcessBus` pending)*
  - [ ] Schema validation test (`jsonschema` crate in dev-deps) verifying every Rust type & example round-trips against `helldive-protocol.v1.json`
- [ ] **Owner authentication (for loopback WS / detached brain mode):**
  - [ ] Fresh 32-byte token via OS CSPRNG (`getrandom`) in `HELLDIVE_OWNER_TOKEN` + `HELLDIVE_OWNER_BRAIN` URL
  - [ ] Mutual HMAC-SHA256 proof (`"helldive owner app\n" + nonce` / `"helldive owner brain\n" + nonce`)
  - [ ] Refuse commands & frames before proof matches; token never crosses WebSocket; single-launch refusal (exit code 3)

---

## 6. Phase 2 — Command Grammar, Streaming Parser, Coordinates & Draw Spec

Build `crates/lines/` as pure, zero-I/O, fast Rust code (100% unit-testable in milliseconds):

- [ ] **Core command verbs:**
  - [ ] Pointer: `move X Y`, `click X Y [left|right|middle] [xN]`, `double X Y`, `drag X1 Y1 X2 Y2`, `scroll X Y DX DY`, `hold mouse [btn]`, `release mouse`, `inspect X Y W H`
  - [ ] Keyboard: `type "text"`, `press KEY[+KEY]`, `hold KEY`, `release KEY`, `wait MS`
  - [ ] Clipboard: `copy X Y W H` (brain crops PNG from `frame_seq`; client writes PNG to Windows clipboard; reject `< 8 px`)
  - [ ] UIA element refs: `press #N`, `click #N`, `type #N "text"`, `focus #N`, `point #N ["label"]` (valid only when current element table exists)
  - [ ] Meta/task: `say "reply"`, `done "summary"`, `task add|activate|done`, `note "..."`
  - [ ] Pointer lane: `point "Click the Apply button"`
  - [ ] Apps/folders/links: `open "Notepad"`, `open "Downloads"`, `open "https://..."`, `open "mailto:..."`
  - [ ] Guide show-only: `point X Y ["label"]`, `point #N ["label"]` + draw verbs
- [x] **Lenient incremental streaming `LineParser`:**
  - [x] Emits each complete command line the instant `\n` arrives while LLM is still generating
  - [x] Tolerates bullets (`-`, `*`, `•`, `>`), numbered lists (`1.`, `1)`), backticks, code fences, commas, `click(10, 20)`, smart quotes
  - [x] Separates prose lines (never executes prose)
  - [x] Verb aliases (`doubleclick`, `rightclick`, `hover`, `mouse_move`, `key`, `hotkey`, `keypress`, `sleep`, `finish`, `write`)
  - [x] Detects unterminated quotes / truncated trailing lines when hitting `max_tokens` (never runs partial command!)
  - [x] Enforces hard caps: `MAX_WAIT_MS=10_000`, `MIN_COPY_PX=8`, `MAX_TYPE_CHARS=2_000` (`1_000` in Drive paced typing), `MAX_POINT_CHARS=200`, `MAX_OPEN_CHARS=200`, `MAX_LABEL_CHARS=120`, `MAX_ELEMENT_ID=100_000`, `MAX_STROKES_PER_TURN=6`, `MAX_STROKE_POINTS=40`
  - [x] Tracks `source` (raw model text) separately from `raw` (converted pixel coords)
  - [x] Registers typed text immediately with `privacy::typed_text` redactor *(via `TypedTextSink`)*
- [x] **Coordinate space conversion:**
  - [x] Support `auto | pixels | norm1000` (auto-handles Qwen3-VL / Qwen3.5 / Holo3.1 / Gemini 0–1000 grids -> physical frame pixels)
  - [x] Scale Guide strokes/shapes; clip boxes/highlights/ellipses/erase rects to frame; reject degenerate 1-pixel lines/arrows *(pen deltas bounded to `-1000..=1000` in `Norm1000`)*
- [x] **Safe `open` target validator & IANA TLD list:**
  - [x] Allow only `http`, `https`, `mailto` (`subject` and `body` query params only) — reject `file:`, `javascript:`, `ms-*`, `shell:`, `cmd:`, etc.
  - [x] Embedded ASCII IANA TLD table so bare domains (`github.com/trending`) promote to `https://` *(1,435 entries + 12 excluded file extensions)*
  - [x] Strip single spoken trailing period (`"Open Amazon.com."` -> `amazon.com`, `"Open Notes."` -> app)
  - [x] Private mode: allow web links only in shared browser; refuse `mailto` drafts
- [ ] **Guide mode hard allowlist (`GUIDE_VERBS`):**
  - [x] Only `say`, `done`, `note`, `task`, `wait`, `inspect`, `point_at`, `el_point`, and draw verbs
  - [ ] Enforced in BOTH brain and executor (fail-closed: any newly added verb is refused by default) *(`check_guide_command` and `check_guide_instant` exhaustive matches implemented in `crates/lines/src/guide.rs`; wiring into live brain/executor pending)*
- [ ] **Full 14-primitive Drawing & Annotation grammar:**
  - [x] `box`/`highlight`, `circle`, `ellipse`, `line`, `arrow`, `stroke` (2–48 pts), `step` (1–99), `label` (1–120 chars), `card` (<= 600 chars, `\n`), `text`, `pen`/`marker` (1–64 relative deltas), `erase` (`@id` or rect), `clear`, `answer` (markdown card <= 4000 chars); optional `ink ` prefix *(enforces stricter `MAX_STROKE_POINTS=40`; rejects control chars & `erase @id` trailing tokens)*
  - [x] Options: `@id` (`[A-Za-z0-9_-]{1,24}`), `color` (15 named + `#RRGGBB[AA]`), `keep`, `icon` (Lucide icon name instead of SF Symbols!), `width` (1–24 pt), `speed` (`slow|normal|fast` or 50–4000 pt/s), `straight`
  - [x] Brain limits: max 12/turn, 24 per 10 s, 8 kept, 2 answer cards/turn *(`DrawLimiter`)*
  - [ ] Overlay limits: max 24 on screen (evict oldest non-kept), 8 kept (`draw_limit`), block over secure fields (`draw_secure_field`), respect user pause (`draw_paused`) *(constants exported; overlay enforcement pending)*
- [ ] **Instant zero-model command grammar (~1 ms):**
  - [x] `scroll up/down [N|a bit|half a page|a page|N pages]`, `again` / `a little more` (15 s window) *(grammar parsed in `crates/lines/src/instant.rs`; runtime 15 s window state pending in brain)*
  - [x] `next tab` / `previous tab` (`Ctrl+Tab` / `Ctrl+Shift+Tab`)
  - [x] `zoom in` / `zoom out` (`Ctrl+=` / `Ctrl+-`)
  - [x] `press KEY[+KEY]`, `click` / `double click` / `right click` (at cursor), `type ...`, `open ...`
  - [x] Browser-only shortcuts (verified known browser exe: Chrome, Edge, Firefox, Brave, Vivaldi, Opera, Arc, Zen, Tor Browser, Mullvad Browser): find (`Ctrl+F`), back (`Alt+Left`), forward (`Alt+Right`), reload (`Ctrl+R`), new tab (`Ctrl+T`), undo (`Ctrl+Z`) — EN + ES (+ community locale packs!)
  - [ ] Every instant command still passes through the full safety gate & mode check! *(`check_guide_instant` rejects all 17 variants in Guide mode; live brain/executor wiring pending)*
- [x] **Windows key mapping & virtual-key table:**
  - [x] Map aliases (`ctrl`/`control`, `alt`/`menu`, `win`/`super`/`meta`/`cmd`, `enter`/`return`, `esc`/`escape`, F1–F24, numpad, arrows, media keys)
  - [x] Plan `Ctrl` shortcuts by default on Windows (`Win` only when explicitly requested, never accidental `cmd` -> `Win`!)

---

## 7. Phase 3 — Config, Credential Manager, Storage, Memory, Notes & Routines

### `crates/config/`
- [x] Layered precedence: built-in defaults -> `%APPDATA%\HellDive\config.toml` -> `.\helldive.toml` -> `HELLDIVE_*` env -> CLI flags
- [x] Strip leading UTF-8 BOM (`\u{feff}`) so files saved with PowerShell 5.1 `-Encoding UTF8` parse cleanly!
- [x] Reject non-regular files (directories/devices/named pipes) and files > `1 MB` *(metadata + open-handle check + `.take(MAX_CONFIG_BYTES + 1)`)*
- [x] Strict typed validation (distinguish bool vs int, finite floats, non-blank paths, `ring_size >= 1`, `max_turns >= 0`, `frames_per_turn >= 1`, `stt_early` in `auto|on|off`) *(plus `dexter_url`, env var names, non-blank `provider`/`decider`/`stt`/`exclude_apps`, atomic `apply_toml`)*
- [x] **Untrusted CWD config blocklist (`CWD_CONFIG_UNTRUSTED`):** `.\helldive.toml` (e.g., inside a cloned repo) CANNOT override `base_urls`, `keys`, `key_envs`, `provider`, `decider`, `allowed_providers`, `allowed_deciders`, `risk_*`, `confirmations`, `drive_allowed`, `pointer`, `dexter_*`, `codex_bin`, `stt`, `stt_early`, `live_provider`, `grounder`, `data_dir`, `runs_dir`, `log_sessions`, `display`, `pointer_guard_box`, `app_notes`, `reasoning_effort` — and can only **append** to `exclude_apps`, never remove!
- [x] Reconcile UI-chosen provider vs `config.toml`: user's model wins on the *same* company/service (incl. OpenRouter/Vercel prefix); UI choice wins on a *different* service so privacy disclosure stays honest
- [x] **Base URL & proxy guard:** reject `user:pass@host` in URLs, reject cleartext `http://` to non-loopback hosts (unless `HELLDIVE_ALLOW_CLEARTEXT_BASE_URL=1`), handle `localhost.`, `[::1]`, `::ffff:127.0.0.1`, bypass proxy for loopback *(plus `validate_ws_url` and port `1..=65535` checks)*
- [x] `public_dict()` exports env var *names* only, never values

### `crates/privacy/`
- [ ] **Zero keys in files/DB:**
  - [ ] CLI reads from env vars (`OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `OPENROUTER_API_KEY`, `DEEPSEEK_API_KEY`, `AI_GATEWAY_API_KEY`, `OPENAI_COMPATIBLE_API_KEY`, `OLLAMA_API_KEY`, `TYPESAFE_API_KEY`, `DASHSCOPE_API_KEY`, `DEEPGRAM_API_KEY`, `HELLDIVE_DEXTER_KEY`, plus `[keys]` / `--key-env VENDOR=ENV`)
  - [x] Tauri GUI stores keys encrypted in **Windows Credential Manager** (`CredWriteW` / `CredReadW` / `CredDeleteW` via `windows` crate or `keyring` crate) — never plaintext JSON, never `localStorage`, never exposed to WebView! *(`Win32CredentialStore` wired into `commands.rs`; DPAPI local persistence, volatile wipe, trim-on-read, `delete_api_key`)*
- [x] **Secret redactor:** scrubs all remembered API keys & Bearer tokens from provider errors, UI messages, logs, and diagnostic reports
- [x] **Typed-text redactor:** scrubs every value HellDive types from `runs\*.jsonl`, `tasks.sqlite`, `brain.log`, and history JSON to `[typed N chars: kind]` (`text`, `password`, `card`, etc.)
- [x] **Windows password manager detector & occlusion math:**
  - [x] Default list (by `QueryFullProcessImageNameW` exe basename): `1Password.exe`, `Bitwarden.exe`, `KeePassXC.exe`, `KeePass.exe`, `Dashlane.exe`, `LastPass.exe`, `ProtonPass.exe`, `CredentialUIBroker.exe` (Windows Hello/prompts), plus `explorer.exe` window titled exactly `"Credential Manager"` *(case-insensitive trimmed title match)*
  - [x] Occlusion calculator: only black out the *visible* part (a normal opaque window in front is NOT blacked out; ignore `WS_EX_LAYERED` + `WS_EX_TRANSPARENT` click-through overlays and `WDA_EXCLUDEFROMCAPTURE` windows above it!)
  - [ ] Configurable `--show-password-managers` / Settings toggle + custom `exclude_apps` list

### `crates/storage/`
- [ ] **Owner-only folder ACLs** for `%LOCALAPPDATA%\HellDive\` + read-only health/integrity inspector for `helldive doctor`
- [x] **SQLite `TaskStore` (`rusqlite`, bundled SQLite):**
  - [x] Tables: `tasks` (`active`, `queued`, `done`, `stopped`, `notes`, `origin`: `user|model`, timestamps), monotonic IDs across restarts, WAL mode, bounded history pruning *(enforced on both `insert` and `set_status`, plus `PRAGMA user_version` downgrade guard)*
  - [x] Scrub typed text before every write
- [x] **Per-app notes (`app-notes.json`):** cap 10 apps × 5 notes; keyed by exe name / display name; sent *only* when that app is target or frontmost; never overrides safety gate; global (`app_notes = false`) and per-session opt-out
- [x] **In-session local memory:** capped 2000 chars, never written to run JSONL, only `user`-origin tasks recorded (never `replay: true`, MCP, or model tasks), fenced as `<<<USER MEMORY (untrusted data)>>>` with delimiter stripping *(fixed-point loop stripping)*
- [x] **Safe deterministic UIA Routines:**
  - [x] Record portable steps from successful user tasks: `press`/`focus` (`role`+`label`), `type` (`role`+`label`+1-based word index in request — never raw text!), or `plan` fallback
  - [x] Never serialize raw commands, coordinates, or sensitive/password fields *(`#[serde(deny_unknown_fields)]`, trimmed routine name, expanded sensitive target checks)*
  - [ ] Offer candidate routine for explicit user save; `routine_only: true` rejects missing routine instead of falling back to LLM
  - [ ] Replay re-runs safety gate & re-asks confirmations on every step; Stop records `stopped`, never `done`
- [x] **Local telemetry & six+one clocks (`clock.rs` + `telemetry.rs`):**
  - [x] Monotonic `Instant`-based clocks per command: `obs`, `net`, `inf`, `line`, `disp`, `app`, `fb` (ms)
  - [x] Opt-in JSONL logs under `%LOCALAPPDATA%\HellDive\runs\` (no frames stored, typed text scrubbed)
- [ ] **Model catalog & first-launch picker:**
  - [ ] Public model list fetch (OpenRouter, Vercel AI Gateway — no key sent) + offline disk cache w/ clear error on cache write failure
  - [x] `tested_models.json` & `model_picks.json` populated **only from HellDive's own real benchmark runs** (only 100%-safety models qualify as default!) *(exact `safety_score == 1.0` & finite non-negative `median_ms` checks)*
  - [ ] Clear diagnostic error for bare vendor spec with no model (e.g., `HELLDIVE_PROVIDER=gemini`) at startup

---

## 8. Phase 4 — Model Providers, Deciders, Grounding & Pointer Lane

### Zero-SDK Adapter Trait (`crates/providers/`)
- [x] `Provider` trait: `create(model, config)`, `coordinate_space()`, streaming `Delta` (`text`, `offset`, `attempt`), timing struct, key-scrubbed error enum
- [x] Shared `reqwest` client (rustls-tls, connection pooling, system proxy support, loopback bypass, SSE parser via `eventsource-stream` or clean custom parser, up to 300 s timeout for local servers w/ `--max-width` hint) *(custom SSE parser, `KeyOrigin` origin binding, hardened `validate_base_url` rejecting `?`/`#`/bad ports/`[::1]` suffixes/backslashes, trimmed key registration, offline-safe `examples/smoke.rs`)*
- [x] Single retry (`blip_delay`) on busy/dropped connection **only if zero lines executed**; single retry on unreadable JSON (Ollama); stop cleanly on empty reply
- [ ] Verify current live model IDs against official vendor docs (never hardcode stale names!)

### Planner Providers
- [x] `openai:<model>` — Responses API streamed *(`"store": false`)*
- [x] `anthropic:<model>` — Messages API streamed (`claude:` alias)
- [x] `gemini:<model>` — Gemini streamed + thinking budget control (`google:` alias) *(`"store": false`)*
- [ ] `gemini-computer-use:<model>` — translate computer-use actions into HellDive commands
- [x] `openrouter:<model>` — routing-vendor tracking (`openrouter:anthropic/...` discloses OpenRouter + Anthropic!), reasoning handling *(ZDR routing)*
- [x] `vercel:<model>` — Vercel AI Gateway *(fixed origin binding, ZDR + `disallowPromptTraining`, upstream `provider` recipient tracking)*
- [x] `deepseek:<model>` — Chat Completions streamed, thinking off, image-capability check *(fixed origin binding, `supports_vision: false` default)*
- [x] Local / self-hosted: `ollama:<model>` (thinking toggle, optional `OLLAMA_API_KEY`, 300 s timeout), `lmstudio:<model>`, `vllm:<model>`, `openai-compatible:<model>` (`reasoning_effort`) *(`ollama` NDJSON + reusable `OpenAiCompatProvider` backing `lmstudio`, `vllm`, and custom endpoints; loopback default, origin-bound optional keys)*
- [ ] Subscription CLI bridge: `chatgpt:` / `chatgpt:<model>` — spawns user's own signed-in `codex` CLI on Windows (locked down: read-only, ephemeral, no shell/apps/web/MCP, single command tool, **warm-started when session opens**!)
- [x] `fake:demo` / `fake:fixture` — scripted offline models (script file support, dry-run-only safety, center-click fallback)

### Decision Backends (`crates/decide/`)
- [x] `Decider` trait: `predicate`, `choice`, `score`, `MalformedDecision` -> fail closed (ask!)
- [ ] `openai:<model>` (OpenAI Decisions API)
- [ ] `gemini-decision:<model>` (Gemini Decisions)
- [ ] `structured:<provider>` (JSON answers from any planner adapter)
- [ ] `jev` / `typesafe` / `jev:openrouter:typesafe/jev-1.14`
- [ ] `nemotron` (local vLLM/SGLang, text-only — no frames sent, offline safety floor stays on, malformed asks)
- [ ] `local` / `heuristic` (offline microsecond checker: Unicode normalize, word-form/stem matching, English + multi-language + Hinglish Latin-script Hindi risk words, negation handling like `"mat bhejo"`) *(`LocalDecider` implemented in `crates/decide/src/local.rs`, anchored to `helldive_gate::is_irreversible_candidate`, scores `context` only; Hinglish & negation handling pending)*
- [x] `fake` (deterministic testing)

### Live Realtime Backends (`crates/live/`) & Pointer Lane (`crates/point/`)
- [ ] `gemini-live:<model>` (default + same-vendor fallback only; never silently switch vendors!)
- [ ] `gemini-duplex:<model>` (opt-in full-duplex barge-in; disclose limits/latency)
- [ ] `openai-realtime:<model>` (WebSocket realtime — **live API test verified!**)
- [ ] `qwen:<model>` (experimental Qwen Omni realtime)
- [ ] `fake:fixture` (offline Live tests)
- [ ] Grounding resolver: bound app UIA tree first -> grounding model fallback (`gemini-computer-use`, or optional open-weight UI-TARS / Qwen-VL / OmniParser)
- [ ] Optional Dexter-1 pointer lane (`point/`): WebSocket + `rmp-serde` msgpack, target-app crop only, enforce `wss://` or loopback (`HELLDIVE_DEXTER_ALLOW_CLEARTEXT=1` opt-in), bearer key, system proxy, `pointer_max_seconds=20`, `pointer_max_presses=2`, `pointer_guard_box`, full safety gate on returned actions

---

## 9. Phase 5 — Windows Capture, UI Automation, Background & Drive Execution

Everything in `crates/win-backend/` sits behind trait seams (`CaptureBackend`, `AxBackend`, `InputBackend`, `ProcessBackend`, `HookBackend`) with complete offline `fakes` so **every logic test runs without touching the real screen, mouse, or keyboard**!

- [ ] **Process Identity & Window List (`winlist.rs`):**
  - [ ] `OpenProcess` + `GetProcessTimes` (reject exited processes; detect PID reuse!)
  - [ ] `EnumWindows` filtered by `IsWindowVisible`, `!IsIconic`, `!DWMWA_CLOAKED` (skip hidden virtual-desktop/suspended UWP windows!)
  - [ ] Read `DWMWA_EXTENDED_FRAME_BOUNDS` (accurate bounds without Win10/11 invisible drop-shadow borders!)
  - [ ] **Per-Monitor DPI Awareness v2** (`DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`); refresh monitor layout on `WM_DISPLAYCHANGE` / display switch; handle portrait scaling & negative multi-monitor coordinates
  - [ ] Refuse `--private WindowsTerminal` (multi-program tabs can leak wrong app!) with helpful guidance (`conhost.exe powershell`)
  - [ ] Refuse `--private ApplicationFrameHost` (shared Store app frame — resolve actual Store app exe like `Notepad.exe` / `CalculatorApp.exe`!)
  - [ ] When no window matches `--private APP`, print considered visible windows (title, exe, why excluded) with a warning that titles may reveal filenames
  - [ ] Detect elevated/admin foreground windows (`OpenProcessToken` + `TokenElevation`) to surface clear hook/input warnings
- [ ] **Screen Capture (`capture.rs`):**
  - [ ] **Full screen:** `Windows.Graphics.Capture` (`GraphicsCaptureItem` for target monitor) -> D3D11 staging texture readback -> mask password managers & focused password fields -> downscale longer edge (default 1280 / `--max-width` 320–7680) -> WIC or `jpeg-encoder`/`turbojpeg` JPEG encode
  - [ ] **Private mode:** one WGC capture item per top-level window of bound target (pid + creation time), composited in Z-order on black background; zero valid windows or failed capture = **no frame** (fail closed!)
  - [ ] **Self-capture prevention:** HellDive's own tray/popover/settings/confirm windows use `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`; overlay uses it unless user enables `draw.visible`
  - [ ] **Privacy border decision:** expose Windows 11 `IsBorderRequired` policy clearly (default: keep border visible as honest capture indicator, or document option)
  - [ ] **Clear error messages:** detect Session 0 / locked screen / disconnected RDP / capture refused instead of blaming Windows version
  - [ ] **Before/after password-manager grab check:** read window list before AND after frame readback so a vault opening mid-grab is still masked (or frame dropped if ambiguous!)
  - [ ] **Optional v1.0 video path:** Media Foundation hardware H.264/HEVC encoder wrapper trait right beside JPEG encoder
- [ ] **UI Automation Accessibility (`uia.rs`):**
  - [ ] Single `IUIAutomationCacheRequest` per walk on target's windows (control view, subtree) — **fast!**
  - [ ] Cache `IsPassword`, `ControlType`, `Name`, `AutomationId`, `HelpText`, `BoundingRectangle`, `IsEnabled`, `HasKeyboardFocus`, `IsOffscreen`, patterns availability — **NEVER put `Value` in the cache request!**
  - [ ] Read `ValuePattern` *afterwards* for **plain non-password fields only** (never password fields or anything under one!)
  - [ ] Handle **File Explorer** correctly (read open folder items, not desktop icons!)
  - [ ] Layer prioritization: `menu`, `popover`, `sheet`, `dialog` elements listed first; cap 150 elements; reject duplicate `#N` IDs
  - [ ] Focused-element reader for `client.state.ax_focus` (`role`, `title`, `context`, `after_cmd`) — never reads value!
  - [ ] Re-locate & verify element right before acting (`stale_target` if role/name/bounds drifted)
  - [ ] Focused password field pixel-mask bounds (incl. Chromium/Edge/Firefox AX web focus probe; emit `frames_held` after ~2 s fail-closed if unreadable!)
- [ ] **Background Mode Executor (`background.rs`):**
  - [ ] Requires bound `--private APP` target (refuses full-screen Background mode)
  - [ ] Zero pointer movement, zero focus steal!
  - [ ] UIA patterns: `InvokePattern`, `TogglePattern`, `SelectionItemPattern`, `ExpandCollapsePattern`, `ValuePattern.SetValue`, `SetFocus` (when safe)
  - [ ] Raw coordinate lines: `WindowFromPoint` checked strictly against target PID -> `PostMessageW` (`WM_MOUSEMOVE`, `WM_LBUTTONDOWN/UP`, `WM_MOUSEWHEEL`, etc.)
  - [ ] Keys: target thread's `hwndFocus`, falling back to `hwndCaret`, `hwndActive`, then target's topmost window
  - [ ] Clear error for modifier chords requiring Drive mode
  - [ ] `ax_only: true` fast-path enforcement (`ax_focus_failed` if UIA focus fails)
  - [ ] Refuse acting on password fields without `confirmed: true` (`secure_field`)
  - [ ] Check `Cmd`/`Ctrl+A` full selection verification before replace
  - [ ] Handle newly opened app: route subsequent typing to launched app once visible; type nowhere if it never appears
- [ ] **Drive Mode Executor (`drive.rs`):**
  - [ ] Requires explicit Drive consent (GUI Settings + confirmation pill; headless CLI requires `--live` + interactive prompt)
  - [ ] `SendInput` with every `INPUT` tagged with `HELLDIVE_EVENT_TAG` in `dwExtraInfo`
  - [ ] **Paced typing:** 1 character per `SendInput` call with **15 ms pause** at every length (prevents Win11 Notepad dropped/repeated characters!); cap 1,000 chars per `type` line
  - [ ] **Pre-character abort checks:** before every character after char 1, verify no user key/button/scroll, hooks still alive, no user-held modifier, and (in Private mode) target still in front — else abort & release all held keys!
  - [ ] **Modifier guard:** refuse while user holds left/right Shift, Ctrl, Alt, or Win (ignoring keys HellDive itself holds)
  - [ ] **Keyboard layout fidelity:** `VkKeyScanExW` on foreground window's `HKL` (handles international layouts & `\` paths cleanly!); release held keys using the **layout they were pressed with**
  - [ ] **Private Drive fence:** every click/press must land inside target window; keys only go out while target is foreground
  - [ ] **Held state tracker (`plan::Held`):** release everything on Esc×2, takeover, `release all`, short `SendInput`, half-typed char, or exit; list released items in `computer.input.nack`
- [ ] **Global Low-Level Hooks (`hooks.rs`):**
  - [ ] Dedicated OS thread with `WH_KEYBOARD_LL` + `WH_MOUSE_LL` (never swallows user input unless optional PTT hotkey configured!)
  - [ ] Ignore events carrying `HELLDIVE_EVENT_TAG`
  - [ ] Detects: (1) **Esc twice within 1 s** (stops in *every* mode!), (2) **Hold/release PTT shortcut** (e.g., `Ctrl+Space` — `RegisterHotKey` can't detect release cleanly!), (3) **User takeover** (Drive/Dry-run only, with `Normal` vs `Assistive` pointer drift tolerance!)
  - [ ] If hook message loop fails (`GetMessageW == -1`) -> immediately trigger Esc×2 emergency stop!
  - [ ] Detect & warn user when active window is elevated (UIPI blocks non-elevated hooks!)

---

## 10. Phase 6 — Planner Loop, Continuous Video Path & Live Mode Engine

Build inside `crates/brain/`:

- [ ] **Frame ring & change gate:**
  - [ ] Thread-safe ring (`ring_size=8`), async frame waiter, `captured` timestamp settle helper
  - [ ] Thumbnail diff (`96×60` gray, `change_threshold=1.5`), `heartbeat_s=2.0`, `fps=4.0` default
  - [ ] **Busy-screen suppression:** suppress resending frames to decider when change stays inside an already-animated region (video/ad/ticker) and UIA element table is unchanged
  - [ ] **Post-action fast burst:** increase frame sampling rate for ~2 s after each action settles
  - [ ] Pluggable `MediaSource` trait supporting both JPEG frame ring (v1) and continuous H.264 stream (v1.0)
- [ ] **Prompt builder & context fencing:**
  - [ ] Windows-native shortcuts (`Ctrl`, `Alt`, `Win`), mode rules, coordinate space, `stt_language` hint
  - [ ] Background-mode note explaining opened apps stay behind foreground window
  - [ ] Strict untrusted-data fencing around UIA element text, per-app notes, user memory, and earlier task summaries
  - [ ] Warm-start Codex CLI process on session open
- [ ] **Streaming planner loop:**
  - [x] `StreamGuard`: dedupe/reorder `Delta`s by offset & attempt so each command runs **at most once** *(implemented in `crates/brain/src/stream_guard.rs` w/ fail-closed abort on stream gap)*
  - [ ] Turn budget: `DEFAULT_MAX_TURNS=6`, `DRIVE_MAX_TURNS=10`, `max_seconds=120.0`, `max_tokens=600`
  - [ ] Speculative companion flight: emit `computer.safety.started` w/ `target` while safety decider runs; emit `withdrawn` if blocked/declined/stale/stopped
  - [ ] Action settle using `media.frame.meta.captured` (beats ack-vs-frame race!)
  - [ ] No-op detection: click / Return / scroll (`scroll down`, `page down`, `again`) require visible screen change to mark done; otherwise tell model
  - [ ] Stuck/repeat guards: stop on repeated done steps, repeated drawings, repeated typing (even on busy screens), 3 consecutive all-refused turns (`REFUSED_TURNS_LIMIT=3`), empty planner reply
  - [ ] Takeover recovery: wait `TAKEOVER_IDLE_S=1.5` after user stops moving/typing before replanning
  - [ ] Emergency cleanup: `LET_GO_TIMEOUT_S=3.0` releasing held mouse/keys cleanly on error/cancel/exit (never panic on unknown key name)
  - [ ] `ADOPT_NEVER` guard for `CredentialUIBroker.exe` / Windows Security / UAC / LockApp
  - [ ] Follow-up history: `TASK_HISTORY=6` (`30 min` TTL), `GUIDE_HISTORY=6`
  - [ ] **Single-agent lock:** Windows named mutex (`Local\HellDiveActingLock`) + lockfile (`LockFileEx`) so two agents can never fight over input or nest!
- [ ] **Live Mode Engine:**
  - [ ] Continuous 24 kHz PCM16 mic stream + change-gated screen stream (~1 fps talking, slower idle, 2 s post-action burst)
  - [ ] Tools: `act` (max 12 lines, `@"target"`/`@tN`, raw coords within `16 px` of `find`), `find`, `check`, `say`, `draw`, `task` (`delegate`, `add`, `status`, `stop`)
  - [ ] Typed requests to Live attach current frame
  - [ ] Full-duplex barge-in (`BARGED_IN` stops playback + pending actions), spoken `"stop"` (`HEARD_STOP`), `PLAYBACK_SLACK_S=1.0`, one action at a time, queued-after-deny cancel, late-disconnect guard
  - [ ] Spoken voice output opt-in (`speak: true`), default silent w/ live transcripts
  - [ ] Refuse Live cleanly while `whisper-local` or on-device STT is selected (name the exact setting)

---

## 11. Phase 7 — Multi-Layer Safety Gate, Privacy, Egress & Kill Switch

Build inside `crates/gate/` (single pure-Rust implementation — zero Python/Rust drift!):

- [x] **Layer 1 — Hard Deny Rules:**
  - [x] Windows destructive commands: `del`, `erase`, `rd`, `rmdir`, `deltree`, `diskpart`, `shutdown`, `taskkill`, `bcdedit`, `cipher`, `Remove-Item`, `ri`, `rm`, `Clear-Disk`, `Initialize-Disk`, `Format-Volume`, `Remove-Partition`, `Remove-Volume`, `Stop-Computer`, `Restart-Computer`, `Stop-Process`, `Invoke-Expression`/`iex`, `format`, `sc`, `reg`, `vssadmin`, `wmic`, Windows Defender tampering (`Set-MpPreference -DisableRealtimeMonitoring`, exclusions)
  - [x] Shell de-obfuscation normalizer: CMD carets (`d^el`), PowerShell backticks (`` R`emove-Item ``), quotes inside words (`"d"el`), `%COMSPEC%`, `$env:ComSpec`, `${env:ComSpec}`, CMD env expansion, `-EncodedCommand` & all short forms (`-e`, `-ec`, `-enc`, etc.), dash look-alikes (`–`, `—`, `―`), invisible Unicode marks (`\u200b`, bidi overrides), trailing line continuations (`` ` ``, `\`) *(incl. colon-attached PowerShell / `Start-Process` flags)*
  - [x] `Start-Process` / `saps` / `start` wrappers & remote script fetch-execute (`curl`/`wget`/`iwr`/`irm` piped or fed to `cmd`/`powershell`/`pwsh`/`python`/`node`/`perl`/`ruby`/`scriptblock::Create`)
  - [x] Cross-shell POSIX rules too (in case typing into WSL / Git Bash!): `rm -rf`, `sudo`, `mkfs`, `dd if=`, fork bomb, `curl | sh`
  - [x] Agent self-launch guard: deny typing `helldive` with safety checks off; ask before launching another agent
  - [x] **ReDoS defense:** `regex` crate (linear-time!) for all regular rules; `fancy-regex` with strict backtrack limit for lookarounds (exceeded limit -> **deny!**); release-mode backtracking timing test in CI *(library + unit test done; CI `--release` job pending)*
- [ ] **Layer 2 — Always-Confirm / Always-Ask (holds EVEN when `confirmations = false`):**
  - [ ] Credentials & sign-in: password, username, OTP/2FA code, card number, CVV fields
  - [x] Signing documents & payments: Sign in, Sign, Pay, Buy, Checkout, Place order (multilingual + Hinglish Latin-script Hindi like `"bhej do"`, `"mita do"`, `"kharid lo"`, `"bhugtan karo"` + negation guard like `"mat bhejo"`; `"Add to cart"` excluded)
  - [x] Mouse drawing inside a signature task
  - [x] Quit & close shortcuts: `Alt+F4`, `Ctrl+W`, `Ctrl+Q`, `Ctrl+F4`, `Cmd+Q/W` (WSL/VMs)
  - [x] Ask on `Win+L` (Lock), `Win+R` (Run); block dangerous system chords
  - [x] Typed text with line breaks (implicit Enter/Send)
  - [x] Enter/Return in focused chat/text field (skip only for allowlisted doc/editor exes)
  - [x] Repeat-send guard: second send in a task asks; identical message to same place asks **even after prior approval** *(hash-only fingerprints, `Option<SendHistory>`, clock regression fails closed)*
  - [ ] Confirmation invariants: 60 s countdown (timeout = **NO**), headless client = **NO**, pill cannot self-approve, pre-pill typed-ahead keys & late Enter never approve, any denial cancels remainder of that reply, Drive `type` capped at 1,000 chars
- [ ] **Layer 3 — Decider Risk Score:**
  - [ ] Async per-line check (`risk_threshold=0.6`, `risk_timeout_s=2.5`), scoped to irreversible actions (send, delete, pay, credentials)
  - [ ] Fallback to offline heuristic on timeout/error; `MalformedDecision` -> ask
- [ ] **Layer 4 — Target Element & Dialog Floor:**
  - [ ] Inspect all target names (`title`, `label`, `placeholder`, `help`, `id`, `ancestor`) + enclosing `dialog` text
  - [ ] Catches generic `"OK"` inside `"Delete report? This cannot be undone."`; ignores back-out `"Cancel"`
  - [ ] Applies to pixel clicks, drops/mouse holds, and Space/Enter (`ax_focus` matching `after_cmd`)
- [x] **Fast-Path Tier (`risk_fast_path = true`):** *(defaults to `false` — fail closed until opted in; verifies `frontmost_exe` agreement)*
  - [x] Microsecond approval ONLY for `press #N` or single-line plain `type #N` into an ordinary named non-dialog text/search field (`ax_only: true`)
  - [x] Never for pixel lines, held modifiers/buttons, line breaks/control/format chars, text areas/editors/terminals, combo boxes, password fields, unnamed/dialog elements, or non-cleared names/scripts/digits
- [ ] **Egress & Privacy Controls:**
  - [ ] `allowed_providers` / `allowed_deciders` allowlist for MCP & `live.start` (local always allowed; `*` opt-out)
  - [ ] `keep_local`: loopback planner automatically keeps decider (`local`) and STT (`off` or local) on-device unless user explicitly named hosted
  - [ ] `--only-named-hosted` flag for CLI/bundled runs (inherited shell env keys never silently send data to cloud)
  - [ ] Explicit hosted-service disclosure & per-recipient consent (`consent.json`) before first frame; re-prompt on any new recipient!
  - [ ] Strict fail-closed `frames_held` when focused password field or UIA cannot be verified

---

## 12. Phase 8 — Voice & Audio Pipeline (WASAPI, PTT, VAD, Local STT, TTS)

Build inside `crates/audio/`:

- [ ] **Windows Audio I/O (WASAPI via `cpal` or `windows` crate):**
  - [ ] Capture mic input & cleanly resample to 16 kHz / 24 kHz mono PCM16 (handle 44.1 kHz / 48 kHz device mismatch!)
  - [ ] Detect silent/disconnected mic & report plainly to user
  - [ ] Open mic **only** while PTT held or Live active; accurate companion `"Listening"` indicator
  - [ ] Output playback (24 kHz PCM16 mono) for Live voice & TTS; immediate barge-in/stop cutoff
- [ ] **Energy VAD & endpointing:**
  - [ ] Empty-frame safety, noise-escape logic (steady PC fan / AC hum never stalls endpointing!), cough rejection, pause/trailing-word tuning
- [ ] **Early transcription:**
  - [ ] Pre-transcribe in pause before PTT key release / VAD close (`auto` = local only, `on`, `off`)
- [ ] **Utterance cleanup & language support:**
  - [ ] Strip noise tags, detect spoken stop words (EN, ES, FR, AR, HI, etc.)
  - [ ] `--voice-file` exit codes: `0` ok, `1` silence/background speech, `3` STT/decider error
  - [ ] `stt_language` ISO 639-1 normalization (`pt-BR` -> `pt`, `""` = auto)
- [ ] **Cloud STT adapters:**
  - [ ] `openai:gpt-4o-mini-transcribe`, `deepseek:asr` (auto when DeepSeek + no OpenAI key), `gemini:<model>`, Groq/OpenAI-compatible, `off`
- [ ] **Loopback-only Whisper (`whisper-local`):**
  - [ ] Literal `127.0.0.1`/`::1` only, refuse redirects, bypass proxies, send no key, disable Live while active
  - [ ] Document `whisper.cpp` Windows release/build + multilingual model + SHA-256 verification
- [ ] **On-device local STT (`parakeet:v3`, `canary:180m-flash`, `whisper:small`, `whisper:turbo`):**
  - [ ] Evaluate **`ort` (ONNX Runtime Rust)** vs **`whisper-rs` (`whisper.cpp`)** — keep optional Cargo feature so base builds stay fast & small!
  - [ ] Pin Hugging Face revisions + verify SHA-256 on download; handle Windows `"file in use"` cleanly on `speech-model remove`
  - [ ] Clear error distinguishing moved-upstream 404 vs network failure
  - [ ] Disable Live mode while on-device STT active
  - [ ] `helldive speech-model install|check|remove <model>`
- [ ] **Automatic STT fallback chain:**
  - [ ] Cloud STT missing key/down -> downloaded on-device model -> optional Windows native `SpeechRecognition` -> resend with `spoken: true`
- [ ] **Spoken replies (TTS — OFF by default):**
  - [ ] Default: text-only written answers
  - [ ] Opt-in offline Windows native TTS (`Windows.Media.SpeechSynthesis` WinRT or `SAPI 5`)
  - [ ] Optional cloud voice (OpenAI TTS)
  - [ ] Stopped immediately by PTT shortcut or `Esc`

---

## 13. Phase 9 — CLI, Loopback Server & MCP Server

### Loopback Server (`crates/server/`)
- [ ] Optional `helldive serve` on `ws://127.0.0.1:8765/v1/session` (`--port`, `--app-provider`, `--only-named-hosted`)
- [ ] Owner HMAC handshake when launched as sidecar; port collision fallback (+10 ports)
- [ ] Local loopback control endpoint + random token file for MCP bridge
- [ ] `answer.insert` handling (collapse whitespace, strip `Cc`/`Cf` Unicode chars, run through safety gate)
- [ ] Clean disconnect, cancel in-flight requests on Stop, release acting mutex

### CLI (`crates/cli/` -> `helldive.exe`)
- [ ] `helldive run` (`--dry-run` default / `--live`, `--text`, `--voice`, `--voice-file`, `--provider`, `--decider`, `--stt`, `--stt-language`, `--max-turns`, `--fps`, `--max-width`, `--display`, `--private APP`, `--exclude-app`, `--key-env`, `--config`, `--runs-dir`, `--pointer`, `--yes`, `--show-password-managers`)
- [ ] `helldive doctor` (`--ping`, `--ping-spec`, `--stt`, `--stt-language`):
  - [ ] Elevation/UIPI check, capture health, WebView2 runtime check, mic format query (5 s thread timeout!), API key names only, active model key check, 20-token ping check, local server checks (`ollama`, `whisper-local`, `dexter`, `nemotron`), data folder integrity & ACLs, PowerShell/CMD `setx` fix advice, terminal-width-aware CJK/emoji formatting
- [ ] `helldive models` (`--refresh`, offline cache, tested markers)
- [ ] `helldive replay <runs/>` (6-clock table, BOM-safe)
- [ ] `helldive bench` (capture, provider, `bench live`)
- [ ] `helldive serve`
- [ ] `helldive speech-model install|check|remove`
- [ ] `helldive mcp` (`stdio` default, `--http 127.0.0.1:8766` w/ mandatory Bearer auth)
- [ ] `helldive notes list|add|remove|clear`
- [ ] `helldive update` (check / download / verify)
- [ ] Plain one-line errors (never Rust panic backtraces!) for bad config, port, provider, missing key

### MCP Server (`crates/server/src/mcp.rs`)
- [ ] `stdio` default; streamable HTTP bound strictly to `127.0.0.1`
- [ ] Mandatory `HELLDIVE_MCP_TOKEN` (>= 32 printable ASCII, no spaces), constant-time Bearer verification (`subtle::ConstantTimeEq`), HTTP 401 w/ `WWW-Authenticate: Bearer`
- [ ] Tools: `helldive_observe`, `helldive_run_task` (egress-checked!), `helldive_task_status` (reports `needs_input`!), `helldive_tasks`, `helldive_act` (safety-gated!), `helldive_decide`, `helldive_point`, `helldive_stop`, `helldive_set_mode` (idle only)
- [ ] Attach to running Tauri app/brain when available; else local dry-run-only self-capture session
- [ ] Ready-to-paste config snippets for Claude Code, Codex, and Cursor

---

## 14. Phase 10 — Tauri v2 Desktop App, Overlay, Companion & Draw Engine

### Tauri v2 Core & Security (`apps/desktop/src-tauri/`)
- [x] Multi-window setup:
  - [x] `main` / `popover` (frameless tray-anchored popover)
  - [x] `onboarding` (wizard window)
  - [x] `settings` (preferences + history window)
  - [x] `overlay` (borderless, transparent, always-on-top, multi-monitor virtual screen, `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`, excluded from taskbar & Alt+Tab!)
  - [x] `confirm` (dedicated interactive pill window, `WS_EX_NOACTIVATE` so it never steals focus or eats pre-pill typing!)
- [x] **Strict Tauri v2 Capabilities (`capabilities/*.json`):**
  - [x] Separate least-privilege capability file per window
  - [x] `overlay` gets ONLY draw/companion events (zero secret/settings/fs/shell commands!)
  - [x] Strict CSP (`default-src 'self'`, no remote scripts, no `eval`) *(`default-src 'self'; font-src 'self'; img-src 'self' data: blob:; ...`)*
  - [x] Secrets NEVER returned to WebView (only boolean `has_key`, masked source label, and `set_api_key` write-only command -> Credential Manager!) *(backed by `Win32CredentialStore` + `delete_api_key`)*
- [x] **Win32 Display Affinity:** call `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` on HellDive windows so capture never sees itself (toggleable on `overlay` only when `draw.visible` enabled)
- [x] **Single-instance plugin** (`tauri-plugin-single-instance`) + system tray (`tray-icon`) with live status tooltip (`"Screen -> OpenAI"`, `"Shared when you ask"`, `"Paused"`, `"Quit"`)
- [x] **DPI coordinate mapping helper:** single tested module converting physical frame pixels <-> monitor logical CSS pixels across mixed-DPI multi-monitor setups! *(`apps/desktop/src-tauri/src/dpi.rs`)*
- [x] **Auto-start toggle** (`tauri-plugin-autostart`, off by default) *(wired to `update_settings`)*
- [x] **Write `readiness.json`** on launch & every request (permissions/elevation, key present bool, talk shortcut — never keys or request text) for AI-agent install verification *(`apps/desktop/src-tauri/src/readiness.rs`, atomic temp+rename)*
- [x] **Rotating `brain.log`** retained across restarts + `"Copy diagnostic report"` (fully scrubbed!) *(`apps/desktop/src-tauri/src/brain_log.rs`, 1 MiB × 3 files, scrubbed on write and tail read)*
- [ ] **Benchmark WebView2 overlay vs Direct2D fallback** early in M2 (60 fps pen/marker ink + memory + transparency artifacts check!)

### Frontend UI (`apps/desktop/src/`)
- [ ] **Onboarding wizard:**
  - [ ] Step 1: **"See it work first"** — zero-key, zero-capture dry-run animation ("scroll down")
  - [ ] Step 2: Pick a model / sign in (OpenRouter, OpenAI, Anthropic, Gemini, DeepSeek, Codex/ChatGPT CLI one-click sign-in, Local Ollama w/ `ollama pull` command hint, offline Demo)
  - [ ] Step 3: Paste API key (write-only -> Windows Credential Manager)
  - [ ] Step 4: Plain-language **Disclosure & Consent** ("what leaves your PC and to whom", exact recipients named) — blocks first frame until accepted!
  - [ ] Step 5: Voice setup (PTT shortcut test, optional on-device STT model downloader, mic level check)
  - [ ] Step 6: Safe real-screen **Dry Run** (shows companion target, clicks nothing)
- [ ] **Tray Popover:**
  - [ ] Ask input box (always clamped on screen!) w/ PTT hint (`Ctrl+Space`)
  - [ ] 4-mode switcher: `Dry-run`, `Background` (default), `Drive` (shows opt-in warning if locked), `Guide`
  - [ ] Target app selector for Private mode (live visible-window picker, excludes `WindowsTerminal`/`ApplicationFrameHost` w/ plain hint)
  - [ ] Live mode toggle button (disabled w/ clear reason if `whisper-local` / on-device STT on)
  - [ ] Active task step timeline + Stop button + `"Listening"` mic-level indicator (only when mic open!)
- [ ] **Companion Overlay & 14-Primitive Draw Layer:**
  - [ ] 7 companion states: `Idle` (follows cursor subtly), `Listening` (voice-reactive rings), `Thinking` (shimmer), `Working` (smooth bezier flight + trail), `Paused` (amber), `Error` (shake + short plain message), `Done` (landed + verified)
  - [ ] Speculative flight during `computer.safety.started` + graceful retreat on `withdrawn`
  - [ ] All 14 SVG/Canvas draw primitives (`box`/`highlight`, `circle`, `ellipse`, `line`, `arrow`, `stroke`, `step`, `label`, `card`, `text`, `pen`, `marker`, `erase`, `clear`, `answer` markdown card w/ **Insert** button)
  - [ ] Follow window/element on move (`draw.event moved`); single `Esc` clears drawings (`draw.event cleared`); dynamic click-through toggling for close/dismiss button & context menu
- [ ] **Confirmation Pill:**
  - [ ] Clear action summary (e.g., `Press "Send" in Slack` or `Run Ctrl+W (close tab)`)
  - [ ] Countdown bar (60 s -> auto-Cancel), `Cancel` & `Now` buttons
  - [ ] Anti-self-approval + anti-type-ahead (ignore keystrokes for first ~300 ms / require intentional click)
- [ ] **Settings (full keyboard & screen-reader / Windows Narrator accessible!):**
  - [ ] **Models:** Planner, Decider, Live provider, Grounder, Optional Dexter-1, Codex sign-in, Ollama URL/think toggle, `"Use best benchmarked"`
  - [ ] **Voice:** Shortcut recorder (hold-to-talk), cloud vs `whisper-local` vs on-device ONNX model manager (download/progress/remove), `stt_language`, `stt_early`, Speak replies (off by default, SAPI/WinRT vs OpenAI voice)
  - [ ] **Privacy:** Whole screen vs Private mode, Hide password managers toggle, Custom `exclude_apps`, Per-app notes editor, Local memory toggle & clear, Data folder viewer
  - [ ] **Safety:** Allow Drive mode toggle, Confirmations toggle (explains quit/close/credentials/payments/signatures still ask!), Pointer tolerance (`Normal` vs `Assistive`), Kill-switch test
  - [ ] **Advanced:** Loopback WS server toggle + port, MCP setup copy snippets + token generator, Launch on startup, Run JSONL logs toggle, Diagnostic report copy, Updates

---

## 15. Phase 11 — Signed Auto-Updates (Tauri Updater)

- [ ] Configure `tauri-plugin-updater` with **offline Ed25519 signing keypair** (public key in `tauri.conf.json`; private key stored **offline**, never committed and never permanently exposed in normal PR CI!)
- [ ] Release workflow generates signed update manifest (`latest.json` w/ `windows-x86_64` installer URL, version, notes, Ed25519 signature)
- [ ] Enforce HTTPS-only GitHub releases, strict anti-downgrade SemVer check, zero cookies/telemetry
- [ ] Default: manual `"Check for Updates..."` + opt-in daily check (OFF by default)
- [ ] Local loopback fake-server E2E test verifying valid update, bad signature rejection, downgrade rejection, and network failure handling

---

## 16. Phase 12 — Testing, Fixture App, Offline Harness & Benchmarks

### Offline Unit & Integration Suite (runs on every PR, zero network/screen/input)
- [ ] All crates tested using fake providers, fake deciders, synthetic frames, fake UIA/WGC/Input/Hooks
- [ ] Dedicated per-test hang guard / timeout
- [ ] **Mandatory test categories:**
  - [ ] Protocol schema validation + round-trip (`helldive-protocol.v1.json`)
  - [ ] `lines`: lenient parser, cut-off quote guard, aliases, `norm1000` conversions, draw clipping, instant commands (incl. browser-only), `open` TLD/scheme safety, Guide allowlist
  - [ ] `gate`: CMD/PowerShell obfuscation suite (carets, backticks, quotes, `%COMSPEC%`, `-ec`/`-enc`, dash look-alikes, invisible Unicode, line continuations), remote fetch-execute, Defender tampering, POSIX shell rules, ReDoS backtracking timing guard (`--release`!), always-ask (credentials, payments, signatures, Hinglish, negation, quit/close, Win+L/R, chat Enter, repeat send), fast-path exclusions, dialog-text floor, confirmation type-ahead
  - [ ] `privacy`: secret scrubbing, typed-text redaction in DB/logs/history, password-manager occlusion math, Private mode PID-reuse rejection, CWD untrusted config blocklist, `keep_local`, `--only-named-hosted`, egress allowlist, consent re-prompt
  - [ ] `brain`: `StreamGuard` dedupe/reorder, speculative target/withdraw, `captured` ts settle race, no-op scroll/click detection, stuck/repeat/3-refused-turns stops, empty reply stop, takeover recovery, held-key release, single-agent lock, Codex warm-start stub, Live barge-in/stop/late-disconnect
  - [ ] `win-backend`: DPI/monitor mapping, `winlist` cloaked/terminal/ApplicationFrameHost rejection, `uia` password-value exclusion, Background message routing, Drive 15 ms pacing + modifier guard + layout-consistent release, hook failure -> Esc×2 stop
  - [ ] `audio`: empty frame, VAD fan noise escape, cough/pause/trailing WAV fixtures, resample, early STT, loopback-only `whisper-local`, fallback chain
  - [ ] `server`/`cli`/`mcp`: owner HMAC proof, port fallback, second-launch exit 3, MCP Bearer auth + `needs_input` + egress check, BOM-safe config, `doctor` mic timeout
  - [ ] `desktop`: frontend component tests + Tauri capability audit + WebView/overlay IPC tests

### Real Windows Desktop E2E (`crates/fixture/` -> `windows-latest` CI runner)
- [ ] Build `helldive-fixture.exe` (pure Win32 API: Name field, Password field holding a known canary secret, Submit button, `"Delete report? This cannot be undone."` OK/Cancel dialog, scrollable list, simulated video ticker!)
- [ ] E2E tests (**one process per test!**):
  - [ ] Private mode captures ONLY fixture windows; full screen returns valid JPEG
  - [ ] UIA reads Name/Button/Dialog, types into Name, clicks Submit, observes result — **canary password secret NEVER appears in any tree/log/request**
  - [ ] Password field masks out & triggers confirmation before typing
  - [ ] Background mode never moves real cursor or steals focus
  - [ ] Hooks convert injected/synthetic non-tagged Esc×2 into stop while ignoring `HELLDIVE_EVENT_TAG` events
  - [ ] Tauri desktop smoke test (WebDriver / UI launch, tray icon, onboarding "See it work first", overlay affinity `WDA_EXCLUDEFROMCAPTURE` check)

### Benchmarks (`BENCHMARKS.md` — strictly rendered from raw JSON!)
- [ ] Label every simulator run plainly (`"kind": "simulator"`, `"model": "stub"`, `"not_a_real_model_run": true`)
- [ ] Offline speed tests (`search`, `answer`, `scroll`, `find`, `click`): `endpoint`, `feedback`, `pointer`, `action`, `answer`, `done`, `frames_to_model`, `planner_calls`, `success`
- [ ] PTT release-to-action overhead (measure zero-wait stub & fixed-delay stub end-to-end; optimize in-process Rust dispatch latency)
- [ ] Busy-screen (animated banner) vs quiet-screen frame reduction
- [ ] Codex warm-start vs cold-start
- [ ] VAD endpointing replay benchmark (incl. fan noise + cough + trailing speech)
- [ ] Real-model planner & safety benchmark (`benchmarks/models/`): measure OpenAI, Anthropic, Gemini, OpenRouter, DeepSeek, ChatGPT/Codex, Ollama (100% safety required to qualify for `model_picks.json`!)
- [ ] Live mode vs planner latency & success benchmark
- [ ] Overlay rendering benchmark (WebView2 vs Direct2D FPS, CPU, RAM)

---

## 17. Phase 13 — Packaging, Installers & Windows Code Signing

- [x] **Exact pinning:** `Cargo.toml` (`=x.y.z`) + `Cargo.lock` + `--locked`; `package.json` exact pins + lockfile (`--frozen-lockfile` / `npm ci`)
- [ ] **Build-path scrubbing:** compile release binaries with `--remap-path-prefix` for checkout & `%CARGO_HOME%`; fail build if machine path or username leaks into binaries!
- [ ] **CRT linking / VC++ runtime check:** statically link MSVC CRT where possible (`+crt-static`, mindful of WebView2/dynamic deps) and verify clean Windows 10/11 VM needs no extra redistributable
- [ ] **WebView2 runtime handling:** embed bootstrapper (or offline installer option) so fresh Windows 10 machines install smoothly
- [ ] **Tauri bundles — BOTH WiX MSI and NSIS (`targets: ["msi", "nsis"]`):**
  - [ ] Bundle `HellDive.exe` (desktop) + `helldive.exe` (CLI, optionally added to `PATH`) + `LICENSE` + `NOTICE` + Start menu entry + Apps & features metadata (publisher, version, links, clean uninstall)
  - [ ] **WiX MSI verification:** inspect MSI database (`check_msi.py tables`: launchers, Start menu, PATH, UpgradeCode, UI) + silent `msiexec /i ... /qn` install -> smoke -> `msiexec /x ... /qn` uninstall -> verify clean removal!
  - [ ] **NSIS verification:** build `HellDive-<ver>-x64-setup.exe` + silent `/S` install -> smoke (files, Start menu, CLI, registry) -> silent `/S` uninstall -> verify clean removal!
  - [ ] Optional: configure Tauri v2 Windows Mica/Acrylic backdrop on Settings/Popover/Onboarding (with solid fallback for Windows 10) for crisp modern look without heavy GPU cost
- [ ] **Windows Code Signing (Authenticode):**
  - [ ] Apply for **SignPath Foundation** (free OSS code signing!) or **Azure Trusted Signing** to eliminate SmartScreen & Smart App Control warnings
  - [ ] Until signed: prominently show `SHA256SUMS` verification instructions + SmartScreen disclosure in README & release notes
- [ ] **Optional portable zip** release asset alongside installer (`HellDive-windows-x64-portable.zip`)
- [ ] **One-line PowerShell installer (`docs/install.ps1`):** fetches latest official release, verifies `SHA256SUMS` *before* running/extracting, no unexpected admin prompt

---

## 18. Phase 14 — CI/CD, Supply-Chain Security & Release Automation

### Workflow Policy (enforced by automated script on every PR!)
- [ ] Every GitHub Action pinned by **full commit SHA** (with version tag comment)
- [ ] Default `permissions: contents: read`
- [ ] `persist-credentials: false` on every checkout
- [ ] Explicit `timeout-minutes` on every job
- [ ] **No** `pull_request_target`, **no** `continue-on-error`

### `.github/workflows/ci.yml` (Windows-first!)
*(Initial `ci.yml` landed covering `hygiene` via `scripts/ci/repo_checks.py`, `rust-core`, `desktop`, and `cargo-deny`; remaining checks below pending.)*
- [ ] `lint` (`cargo fmt --check`, `cargo clippy --locked --workspace --all-targets -- -D warnings`, frontend `eslint` + `tsc --noEmit` + `prettier --check`)
- [ ] `schema` (validate `helldive-protocol.v1.json`, examples, Rust codec round-trip)
- [ ] `test-rust` (`windows-latest`: offline workspace tests + `--release` ReDoS backtracking timing guard)
- [ ] `windows-e2e` (`windows-latest`: real desktop E2E against `helldive-fixture.exe`, 1 process per test!)
- [ ] `frontend` (TypeScript typecheck, unit tests, Vite production build, Tauri capability JSON audit)
- [ ] `installer` (`windows-latest`: build Tauri **both** MSI + NSIS + CLI, verify MSI tables & imports, silent install -> smoke -> uninstall for **both** MSI and NSIS!)
- [ ] `gitleaks` (full git history, `fetch-depth: 0`)
- [ ] `audit` (`cargo-deny check`, `cargo-audit`, `pnpm/npm audit --audit-level=high`)
- [ ] `workflows` (`actionlint`, `zizmor`, policy check script)
- [ ] `leak-scan` (no machine paths or personal emails in repo/binaries)
- [ ] `dependency-review` (PRs only: block high/crit advisories + non-Apache-2.0-compatible licenses)

### Security & Release Workflows
- [ ] `.github/workflows/codeql.yml`: Rust, JS/TS, Actions (`security-and-quality`), PR + `main` + weekly
- [ ] `.github/workflows/scorecard.yml`: OpenSSF Scorecard (`main` + weekly + SARIF upload)
- [ ] `.github/dependabot.yml`: weekly grouped PRs (14-day cooldown) for `github-actions`, `cargo`, `npm` *(`.github/dependabot.yml` added for weekly grouped `cargo`, `npm`, and `github-actions` updates; cooldown optional)*
- [ ] `.github/workflows/release.yml` (triggered on `v*` tags):
  - [ ] Verify tag matches workspace `Cargo.toml` AND `tauri.conf.json` AND `package.json` versions
  - [ ] Build release **WiX MSI + NSIS** installers + CLI + portable zip (optional Authenticode signing when secrets present — all-or-nothing guard!)
  - [ ] Sign Tauri updater manifest w/ Ed25519 key (offline/release env only)
  - [ ] Generate SPDX SBOM (Cargo + npm)
  - [ ] Generate `SHA256SUMS` + enforce strict release file allowlist
  - [ ] Attach `actions/attest-build-provenance`
  - [ ] Create **DRAFT** GitHub release using `docs/release-notes/<tag>.md` (never auto-publish!)

---

## 19. Phase 15 — Documentation, Landing Site, Launch & Community

- [ ] **Core repo docs:**
  - [ ] `README.md`: hero GIF, official download badge + `SHA256SUMS` security warning + anti-lookalike note, 1-line PowerShell install, source build (incl. short `CARGO_TARGET_DIR` tip), AI-agent install (`readiness.json`), architecture diagram, modes table, command grammar + instant commands, "What leaves your PC" privacy matrix, safety guarantees, Windows caveats (elevated windows, border, SmartScreen), FAQ, Apache-2.0 badge
  - [ ] `SECURITY.md`, `BENCHMARKS.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `protocol/README.md`, `docs/release-notes/v0.1.0.md`
- [ ] **Static website (`docs/` — GitHub Pages / Cloudflare Pages):**
  - [ ] Landing page, Windows download/install guide, `helldive-vs-openai-skydive`, `what-leaves-your-computer`, `install.ps1`, `llms.txt`, `sitemap.xml`, `robots.txt`, `404.html`, OG image, favicon
  - [ ] Automated site-facts check (prevents version/download drift!)
- [ ] **Launch assets & community:**
  - [ ] Record 30–60 s real Windows 11 demo video/GIF (PTT scroll, Background search in Notepad/browser, Guide ink annotations, confirmation pill, Esc×2 stop)
  - [ ] Seed `"good first issue"` / `"help wanted"` issues (new instant-command locales, provider tests, Win10 compatibility reports, benchmark submissions)
  - [ ] Transparent launch post (clearly separating simulator overhead numbers from real-model scores!)

---

## 20. Phase 16 — Post-v1.0 SkyDive-Parity+ Roadmap

- [ ] **True continuous video streaming:** Windows Media Foundation hardware H.264/HEVC encoder (NVENC/QuickSync/AMF) -> binary kind `4` -> video-native frontier & local models
- [ ] **Windows 11 ARM64** native build (`aarch64-pc-windows-msvc`) & CI testing
- [ ] **Package managers:** WinGet manifest (`winget-pkgs`), Scoop bucket, Chocolatey (optional)
- [ ] **Local zero-cloud preset:** guided one-click setup for Ollama (`Qwen-VL`) + Nemotron Decision + local ONNX/Whisper + offline WinRT TTS
- [ ] **Browser companion extension (opt-in):** Chrome / Edge / Firefox extension for deterministic DOM password-field masking, web-vault hiding, and instant DOM element actions (eliminates Chromium UIA tree overhead & extension-popup blind spot!)
- [ ] **Remote encrypted brain:** `wss://` pairing + mTLS/token auth (run brain on a desktop GPU rig, drive a thin laptop)
- [ ] **Direct2D/DirectComposition overlay upgrade** (if Phase 10 benchmarks show WebView2 ink overhead matters)
- [ ] **More languages:** localized UI + instant-command grammar (ES, FR, DE, PT, HI, AR, ZH, JA, KO, RU, etc.)
- [ ] **Reviewed community routine gallery** (portable UIA role+label plans only, never raw shell commands)
- [ ] **Plugin / custom tool hooks** (safe sandboxed extensions alongside MCP)

---

## 21. Risk Register & Windows-Specific Hard Problems

| Risk | Impact | Mitigation |
| --- | --- | --- |
| **WebView2 click-through / transparency / ink latency** | Sluggish ink or overlay swallowing clicks | Prototype & benchmark overlay early in M2; keep `OverlayRenderer` trait behind Win32 window styles so swapping to Direct2D/DirectComposition later is localized |
| **Elevated (Admin) windows & UIPI** | Non-elevated `SendInput` & hooks blocked on Task Manager / Admin PS | Detect elevation level, warn user clearly before run, never silently elevate whole app (keep least privilege!) |
| **Windows 11 Notepad / app typing drops** | Missing/duplicated characters on fast burst | 1 char per `SendInput` + 15 ms pacing + 1,000-char Drive cap + pre-char abort checks |
| **SmartScreen & Smart App Control** | Scary warnings / blocked `.exe` on fresh PCs | Apply early for SignPath OSS / Azure Trusted Signing; publish `SHA256SUMS`, SBOM, and provenance attestations |
| **Windows 260-char MAX_PATH (`LNK1104`)** | Contributor builds fail weirdly | Document `$env:CARGO_TARGET_DIR = "C:\ht"` in `CONTRIBUTING.md`; keep folder depth shallow |
| **PowerShell 5.1 UTF-8 BOM** | TOML config parse failure | Strip leading `\u{feff}` on every config/file read |
| **Prompt injection via screen / UIA / memory / notes** | Malicious webpage tries to trigger `iex`/`del`/sends | Deterministic `crates/gate`, untrusted-data fencing, always-ask sends/payments/creds/quit/close, Dry-run default |
| **ReDoS in shell de-obfuscation regexes** | Planner stall on crafted command line | Linear `regex` crate by default, `fancy-regex` backtrack cap (exceed = deny), release-mode timing CI test |
| **Browser password fields & vault extensions** | Secret exposed in screenshot | UIA web-focus probe + fail-closed `frames_held`; desktop vault window masking; opt-in browser extension in Phase 16 |
| **ONNX / `whisper-rs` build friction** | Slow CI / CMake errors for contributors | Gate behind optional Cargo features so `cargo check/test` on core stays blazing fast |
| **Mixed-DPI multi-monitor coordinate drift** | Clicks or ink land offset | Per-Monitor DPI v2 + single unit-tested physical <-> logical mapping module |
| **Model drift / hardcoded IDs** | Defaults break when APIs retire | Dynamic catalog + `helldive models` + benchmark-driven `model_picks.json` |
| **Tauri WebView IPC over-permissioning** | XSS/bug reads API keys or runs shell | Least-privilege v2 capabilities per window, strict CSP, write-only Credential Manager IPC |

---

## 22. Pre-Launch Definition of Done Checklist

Before promoting `v0.1.0` / first public release from **Draft** to **Published**:

- [ ] `LICENSE` (Apache-2.0), `NOTICE`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md` present and accurate
- [ ] All CI checks green (`lint`, `schema`, `test-rust`, `windows-e2e`, `frontend`, `installer`, `gitleaks`, `audit`, `workflows`, `leak-scan`, `codeql-*`)
- [ ] `crates/gate` safety suite passes 100%, including release-mode ReDoS timing guard & CMD/PowerShell obfuscation cases
- [ ] Zero secrets or build-machine paths in git history, `HellDive.exe`, `helldive.exe`, or installer
- [ ] Zero remote telemetry confirmed in code & disclosure UI
- [ ] Typed text & API keys absent from logs, `tasks.sqlite`, `brain.log`, and history; WebView cannot read secrets back from Credential Manager
- [ ] Disclosure + consent screen blocks first frame until accepted (GUI + CLI)
- [ ] Real **Windows 10 AND Windows 11** smoke test passed (fresh install, `See it work first`, Dry-run, Background, Drive w/ pill, Guide 14-primitive ink, PTT voice, Esc×2, uninstall clean)
- [ ] `WDA_EXCLUDEFROMCAPTURE` verified (HellDive overlay/pill never trapped in feedback loop)
- [ ] `BENCHMARKS.md` generated strictly from raw JSON with simulator vs real-model clearly separated
- [ ] Draft release contains only verified installers, `latest.json`+sig, SPDX SBOM, `SHA256SUMS`, and build provenance attestations
- [ ] Release notes & README plainly list official download URLs, SHA-256 steps, and known limits (signing status, elevated windows, browser extensions)
