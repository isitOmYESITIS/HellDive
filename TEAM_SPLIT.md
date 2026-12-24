# HellDive — 4-Person Team Split & Parallel Execution Plan

> Companion to [HELLDIVE_PLAN.md](./HELLDIVE_PLAN.md).
> **Goal:** Split HellDive (Clean-Room · Windows-Only · Pure Rust + Tauri v2 · SolidJS + Tailwind CSS v4 · WiX MSI + NSIS · Apache-2.0) across **4 people** with balanced workload (~25% each), clean crate/folder boundaries, minimal merge conflicts, and parallel progress from Day 1.

---

## 1. Team Roles at a Glance

| Member | Role | Core Focus | Primary Directories | Est. Share |
| --- | --- | --- | --- | --- |
| **Person 1 (P1)** | **Lead · Brain, Protocol & CLI/MCP** | Architecture, shared protocol, config, storage, planner loop, server/MCP, CLI | `protocol/`, `crates/protocol`, `crates/config`, `crates/storage`, `crates/brain`, `crates/server`, `crates/cli` | ~25% |
| **Person 2 (P2)** | **Windows Systems & Audio** | WGC/D3D11 capture, UIA, Background/Drive input, low-level hooks, WASAPI/STT/TTS, E2E fixture | `crates/win-backend`, `crates/audio`, `crates/fixture`, `tests/e2e/` | ~25% |
| **Person 3 (P3)** | **AI, Safety Gate, Privacy & Benchmarks** | Command/draw grammar, safety gate & ReDoS defense, privacy/redaction, all model/decider/live adapters, benchmarks | `crates/lines`, `crates/gate`, `crates/privacy`, `crates/providers`, `crates/decide`, `crates/live`, `crates/point`, `benchmarks/` | ~25% |
| **Person 4 (P4)** | **Frontend, Tauri v2, Installers & DevOps** | SolidJS UI, click-through overlay & 14-primitive draw layer, Tauri security, MSI + NSIS, CI/CD, branding & docs | `apps/desktop/`, `assets/`, `.github/workflows/`, `scripts/`, `docs/`, `deny.toml` | ~25% |

> **Tip:** Rename `Person 1..4` to actual teammates' names/GitHub handles and drop them straight into `.github/CODEOWNERS`.

---

## 2. Detailed Ownership & Deliverables

### Person 1 — Lead · Brain, Protocol & CLI/MCP
**Owns:**
- `protocol/helldive-protocol.v1.json` & `protocol/README.md` *(source of truth — changes require quick sign-off from whoever consumes the changed event)*
- `crates/protocol/` — `serde` envelopes, binary media framing (`>BdI`, kinds `1..3` + reserved `4`), `InProcessBus` trait (`tokio::sync`), JSON Schema validation tests
- `crates/config/` — layered TOML/env/CLI config, UTF-8 BOM stripping, `CWD_CONFIG_UNTRUSTED` blocklist, URL/loopback/proxy guard, UI-vs-TOML reconciliation
- `crates/storage/` — `rusqlite` `TaskStore` (monotonic IDs, WAL, pruned history), `app-notes.json`, in-session memory fencing, safe UIA routines (recorder + replayer), 6+1 clock JSONL telemetry, model catalog & offline cache
- `crates/brain/` — streaming planner loop, `StreamGuard` (dedupe/reorder deltas), frame ring & busy-screen suppression, speculative target/withdraw, `captured`-ts settle race fix, no-op/stuck/3-refused-turns guards, takeover recovery, `Local\HellDiveActingLock` single-agent mutex, Live orchestrator glue, `doctor` checks
- `crates/server/` — optional loopback WS `/v1/session`, mutual HMAC-SHA256 owner proof, port fallback (+10), `answer.insert`, MCP server (`stdio` + Bearer-authed `127.0.0.1` HTTP, 9 tools)
- `crates/cli/` — `helldive.exe` (`run`, `doctor`, `models`, `replay`, `bench`, `serve`, `speech-model`, `mcp`, `notes`, `update`)
- **Governance:** `Cargo.toml` workspace root, `rust-toolchain.toml`, ADRs (`docs/adr/`), `LICENSE`, `NOTICE`, PR integration

**Key Contract to Ship First (Day 1–3):**
- `crates/protocol` types + trait definitions (`CaptureBackend`, `AxBackend`, `InputBackend`, `HookBackend`, `Provider`, `Decider`, `LiveBackend`, `OverlaySink`) + mock `InProcessBus` so **P2, P3, and P4 never wait on P1!**

---

### Person 2 — Windows Systems & Audio
**Owns:**
- `crates/win-backend/` (behind trait seams + full offline `fakes.rs`):
  - `winlist.rs` — `OpenProcess` + `GetProcessTimes`, `EnumWindows`, `DWMWA_CLOAKED`, `DWMWA_EXTENDED_FRAME_BOUNDS`, Per-Monitor DPI v2, `WM_DISPLAYCHANGE`, refuse `WindowsTerminal` & `ApplicationFrameHost`, elevation/UIPI detector
  - `capture.rs` — `Windows.Graphics.Capture` + D3D11 staging readback + WIC/JPEG encode (full screen + Private per-window Z-order composite on black), `before/after` password-manager grab check, clear Session 0/RDP errors, pluggable video encoder seam (Media Foundation H.264 in M5)
  - `uia.rs` — single `IUIAutomationCacheRequest` (**never cache `Value`!**), `IsPassword` exclusion, File Explorer folder-item fix, layer ordering (`menu`/`popover`/`sheet`/`dialog`), focused-element reader, Chromium/Edge/Firefox web-focus password probe (`frames_held`), `stale_target` re-check
  - `background.rs` — UIA patterns (`Invoke`, `Toggle`, `SelectionItem`, `ExpandCollapse`, `Value`, `SetFocus`), `WindowFromPoint` PID check + `PostMessageW`, target thread focus/caret/active/topmost routing, `ax_only`, newly-launched-app routing
  - `drive.rs` — `SendInput` tagged `HELLDIVE_EVENT_TAG`, **1 char / 15 ms pacing** (1,000-char cap), pre-char abort checks, modifier guard, `VkKeyScanExW` foreground layout & layout-consistent release, `plan::Held` cleanup
  - `hooks.rs` — dedicated thread `WH_KEYBOARD_LL` + `WH_MOUSE_LL` (Esc×2 within 1 s, PTT hold/release, user takeover w/ `Normal`/`Assistive` tolerance, `GetMessageW == -1` emergency stop, elevated-window warning)
- `crates/audio/`:
  - WASAPI mic capture & 24 kHz playback (`cpal` / `windows`), resampling (44.1 ↔ 48 kHz), silent-mic watchdog
  - Energy VAD w/ steady fan/hum noise-escape, cough rejection, pause/trailing tuning
  - Early STT pre-transcription, utterance cleanup + multilingual stop words (`en`, `es`, `fr`, `ar`, `hi`)
  - Cloud STT (`openai`, `deepseek:asr`, `gemini`, Groq/compatible), loopback-only `whisper-local`
  - Optional local ONNX/Whisper feature (`parakeet:v3`, `canary:180m-flash`, `whisper:small`/`turbo`, pinned HF revision + SHA-256) + `speech-model install|check|remove`
  - Automatic STT fallback chain + opt-in offline TTS (`Windows.Media.SpeechSynthesis` / `SAPI 5`)
- `crates/fixture/` — pure Win32 `helldive-fixture.exe` (Name field, Password canary secret, Submit, `"Delete report? This cannot be undone."` dialog, scrollable list, animated banner)
- `tests/e2e/` — real Windows desktop E2E tests (1 process per test!)
- **Note:** Coordinates with P3's `crates/privacy` occlusion math for blacking out password managers inside `capture.rs`.

---

### Person 3 — AI, Safety Gate, Privacy & Benchmarks
**Owns:**
- `crates/lines/` — full command grammar, lenient streaming `LineParser` (bullets, fences, smart quotes, cut-off quote guard, aliases, caps), `norm1000` coord mapping, safe `open` validator + IANA TLDs, Guide allowlist (`GUIDE_VERBS`), 14-primitive draw grammar + limits, instant zero-model commands (~1 ms, EN + ES + extensible, known browsers list), Windows VK/key alias mapping
- `crates/gate/` — Layer 1 hard deny (Windows CMD/PowerShell/Defender + obfuscation normalizer: carets, backticks, quotes, `%COMSPEC%`, `-ec`/`-enc`, dash look-alikes, invisible marks, line continuations, remote fetch-execute, POSIX/WSL rules, agent self-launch guard), ReDoS defense (`regex` + `fancy-regex` backtrack cap + `--release` timing test), Layer 2 always-ask (creds, payments, signatures, Hinglish + negation, `Alt+F4`/`Ctrl+W`/`Ctrl+Q`/`Ctrl+F4`, `Win+L`/`Win+R`, chat Enter, repeat-send guard, anti-self-approval/type-ahead), Layer 3 risk score, Layer 4 dialog/name floor, fast-path (`fast_name_ok`)
- `crates/privacy/` — Windows Credential Manager (`CredWriteW`/`CredReadW`/`CredDeleteW` write-only API for UI), secret scrubber, typed-text redactor (`[typed N chars: kind]`), password-manager exe/title list & visible-region occlusion math, Private mode owner/PID-reuse guard, egress allowlist, `keep_local`, `--only-named-hosted`, consent tracking (`consent.json`)
- `crates/providers/` — zero-SDK `reqwest` (rustls) + `tokio-tungstenite` streaming adapters: OpenAI Responses, Anthropic Messages, Gemini, Gemini Computer Use, OpenRouter (routing-vendor tracking), Vercel AI Gateway, DeepSeek, Ollama (think toggle + `OLLAMA_API_KEY` + 300 s timeout), LM Studio, vLLM, OpenAI-compatible (`reasoning_effort`), Codex/ChatGPT CLI bridge (warm-start, locked down), `fake:demo`/`fake:fixture`
- `crates/decide/` — OpenAI Decisions, Gemini Decisions, Jev/TypeSafe, Nemotron (local text-only), Structured JSON wrapper, Local heuristic (multilingual + Hinglish + negation), Fake
- `crates/live/` — Gemini Live (same-vendor fallback), Gemini Duplex (barge-in), OpenAI Realtime (live-verified!), Qwen Omni, Grounding resolver (UIA first -> grounder), Fake
- `crates/point/` — optional Dexter-1 pointer lane (`wss://` enforced, `rmp-serde` msgpack, `pointer_guard_box`)
- `benchmarks/` + `BENCHMARKS.md` + `model_picks.json` + `tested_models.json` + `SECURITY.md` + safety/fuzz test fixtures (`tests/fixtures/`)

> **Why P3 pairs Grammar + Safety + Models:** The person designing the line parser and model adapters understands *every* trick a model or prompt-injected webpage can emit, so there's zero blind spot between parsing, safety gating, and benchmarking!

---

### Person 4 — Frontend, Tauri v2, Installers & DevOps
**Owns:**
- `apps/desktop/src/` (**SolidJS + TypeScript + Vite + Tailwind CSS v4 + `@kobalte/core` + `lucide-solid`**):
  - Modern Windows 11 Fluent/Mica-inspired dark & light design system, hairline borders, crisp typography, `prefers-reduced-motion`
  - **Onboarding wizard** (`See it work first` zero-key dry run, model/agent picker, write-only API key input, single-screen Disclosure & Consent, voice setup/downloader, real-screen Dry Run)
  - **Tray Popover** (always-on-screen ask box, 4-mode switcher, Private-mode window picker, Live toggle, live step timeline + Stop + mic meter)
  - **Settings & History** (Models, Voice, Privacy, Safety, Shortcuts recorder, Advanced/MCP snippets, Updates, searchable redacted History + Replay, Copy diagnostic report, full keyboard + Windows Narrator a11y)
  - **Transparent Click-Through Overlay** (7-state companion buddy w/ voice-reactive rings, smooth flight trail, speculative safety flight/withdraw, all **14 draw primitives**, markdown answer card w/ Insert button, element tracking, dynamic hit-testing for close/context menu)
  - **Confirmation Pill** (countdown bar, Cancel/Now, anti-self-approval, anti-type-ahead)
- `apps/desktop/src-tauri/`:
  - Multi-window setup (`popover`, `onboarding`, `settings`, `overlay`, `confirm`) + Win32 extended styles (`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`) + `WDA_EXCLUDEFROMCAPTURE`
  - Per-window least-privilege Tauri v2 `capabilities/*.json` + strict CSP + write-only secret IPC
  - Tray icon w/ live destination tooltip, `tauri-plugin-single-instance`, `tauri-plugin-autostart`, `readiness.json`, rotating `brain.log`
  - DPI physical <-> CSS coordinate helper
  - Overlay perf benchmark (WebView2 vs Direct2D fallback decision)
  - `tauri-plugin-updater` config (offline Ed25519 key)
  - **Both WiX MSI AND NSIS** bundles (`targets: ["msi", "nsis"]`), WebView2 bootstrapper, CLI `helldive.exe` bundling
- `assets/` — HellDive logo (light/dark), `.ico`, tray icons, companion graphics, demo GIF/video
- `.github/workflows/` (`ci.yml`, `codeql.yml`, `scorecard.yml`, `release.yml`), `dependabot.yml`, `deny.toml`, `scripts/ci/` (SHA-pin check, leak scan, conflict scan, version sync, `check_msi.py`, MSI & NSIS silent install/uninstall checks)
- `docs/` — static landing site, `install.ps1`, `helldive-vs-openai-skydive`, `what-leaves-your-computer`, `llms.txt`, `sitemap.xml`, release notes
- Code signing prep (SignPath OSS / Azure Trusted Signing) + `SHA256SUMS` + SPDX SBOM + build provenance

---

## 3. Parallel Milestone Matrix (Who Does What, Together)

| Milestone | P1 (Lead / Brain / CLI) | P2 (Windows / Audio) | P3 (AI / Safety / Privacy) | P4 (Tauri / UI / CI) |
| --- | --- | --- | --- | --- |
| **M0 — Foundation** *(Week 1)* | Init Cargo workspace, `rust-toolchain.toml`, `LICENSE`/`NOTICE`, ADRs, `helldive-protocol.v1.json`, `crates/protocol` + mock traits | Scaffold `win-backend` & `audio` trait impls + `fakes.rs`; start `helldive-fixture` | Scaffold `lines`, `gate`, `privacy`, `providers`, `decide` + license check list | Init Tauri v2 + SolidJS + Tailwind v4 skeleton; `deny.toml`; `ci.yml` (`lint`, `gitleaks`, `audit`, `workflows`, `leak-scan`); initial branding |
| **M1 — CLI MVP (`v0.1.0`)** *(Weeks 2–3)* | `config`, `storage` (SQLite + 6 clocks), planner loop + `StreamGuard`, `cli` (`run`, `doctor`, `replay`) | `winlist` (DPI v2), WGC+D3D11 JPEG capture, UIA single-cache, Background act, `SendInput` paced Drive, `WH_KEYBOARD_LL` Esc×2, `fixture` E2E | `lines` parser + instant cmds, `gate` Layers 1–4 + ReDoS tests, `privacy` redaction + vault occlusion, core providers (`openai`, `anthropic`, `gemini`, `openrouter`, `ollama`, `fake`) + `local` decider | Keep CI green; build `win-e2e` job; design system tokens, icons, Onboarding & Popover UI against mock `InProcessBus` |
| **M2 — Tauri App & Overlay (`v0.2.0`)** *(Weeks 4–5)* | Hook `InProcessBus` into Tauri; `readiness.json`; app notes; local memory; speculative safety events; `app_provider` reconciliation | Polish multi-monitor DPI, File Explorer UIA, newly-launched-app routing, `WDA_EXCLUDEFROMCAPTURE` test, Chromium password-field probe | 14-primitive draw grammar + Guide allowlist, fast-path tier, Hinglish/negation/repeat-send rules, Credential Manager API, Codex CLI bridge, remaining providers | Ship Onboarding (`See it work first` + Disclosure), Popover, Settings, History, Confirmation Pill, Click-Through Overlay (7-state companion + 14 draw primitives + answer card); benchmark WebView2 overlay; MSI + NSIS CI jobs |
| **M3 — Voice & MCP (`v0.3.0`)** *(Weeks 6–7)* | Full `server` (loopback WS + HMAC owner proof + MCP 9 tools w/ Bearer auth), UIA Routines, full `cli` (`serve`, `models`, `notes`, `speech-model`, `mcp`) | Full `crates/audio`: WASAPI mic/playback, VAD fan-noise escape, early STT, cloud STT, `whisper-local`, ONNX/Whisper local STT, SAPI/WinRT TTS, WAV fixtures | `deepseek:asr`, `gemini-decision`, `jev`, `nemotron`, egress allowlist + `keep_local` + `--only-named-hosted`, `consent.json`, catalog + `model_picks` scaffolding | Voice UI (shortcut recorder, mic meter, local model downloader, Speak replies toggle), MCP snippet panel, Narrator/keyboard a11y audit, `codeql.yml` + `scorecard.yml` |
| **M4 — Live, Updates & Launch (`v0.4.0`)** *(Weeks 8–9)* | Live orchestrator integration, `bench live`, finalize `v0.4.0` release checks, triage dogfood bugs | Real Windows 10 + 11 compatibility pass (elevated apps, RDP/locked screen, mixed DPI, multi-mic), `bench` audio/capture numbers | `gemini-live`, `gemini-duplex`, live-verified `openai-realtime`, `qwen`, Dexter-1 pointer lane, **real-model benchmark suite** -> `model_picks.json` + `BENCHMARKS.md` + `SECURITY.md` | `tauri-plugin-updater` Ed25519 + fake-server E2E, `release.yml` (MSI + NSIS + portable zip + SBOM + `SHA256SUMS` + provenance), docs site + `install.ps1` + demo video/GIF + launch |
| **M5 — SkyDive-Parity+ (`v1.0.0`)** | Remote `wss://` pairing, plugin hooks, `v1.0` coordination | Media Foundation H.264 continuous video encoder (kind `4`), `aarch64` eval | Video-native model adapters, browser-extension safety contract, expanded locale/routine packs | Direct2D overlay upgrade (if needed), SignPath/Azure code signing, WinGet + Scoop manifests, public `v1.0` launch |

---

## 4. Integration Rules (Zero Blockers, Minimal Conflicts)

1. **Contract-First Unblocking:**
   - P1 freezes `helldive-protocol.v1.json` + trait signatures in **M0**.
   - Until real modules land, **P1** develops against `win-backend::fakes` + `providers::fake`, **P2** runs `helldive-fixture` directly, **P3** tests against synthetic frames & HTTP mocks, and **P4** drives the entire SolidJS/Tauri UI off a mock event emitter!
2. **Strict PR Ownership (Shared Files Need Quick Review):**
   - `Cargo.toml` / `Cargo.lock` -> any dev can add a pinned (`=x.y.z`) dep, **P1 + P4** review (license & audit check).
   - `protocol/helldive-protocol.v1.json` & `crates/protocol/` -> **P1** approves + pings affected consumer.
   - `crates/gate/` & `crates/privacy/` -> **P3** mandatory reviewer on any safety/privacy change.
   - `.github/workflows/` & `deny.toml` -> **P4** mandatory reviewer.
3. **Branching & Sync Rhythm:**
   - Short-lived feature branches (`p1/...`, `p2/...`, `p3/...`, `p4/...` or `feat/...`) -> PR into `main` -> CI must be green -> squash merge.
   - Never hold a branch open > 2–3 days.
   - **Daily async check-in (3 lines):** Done yesterday / Doing today / Blocked on who?
   - **Weekly integration day (e.g., Friday):** Everyone pulls `main`, runs a real end-to-end Windows smoke test together, files bugs immediately.
4. **Offline-First Testing Rule:**
   - Every PR's tests must pass **offline** (no API keys, no real mouse/keyboard, no real screen capture). Only `tests/e2e/` touches the real Windows desktop (against `helldive-fixture.exe`).

---

## 5. Starter `.github/CODEOWNERS` Template

Replace `@handle-*` with real GitHub usernames when initializing the repo:

```text
# Default / Lead
*                               @handle-p1

# Person 1: Protocol, Brain, Config, Storage, Server, CLI
/protocol/                      @handle-p1
/crates/protocol/               @handle-p1
/crates/config/                 @handle-p1
/crates/storage/                @handle-p1
/crates/brain/                  @handle-p1
/crates/server/                 @handle-p1
/crates/cli/                    @handle-p1

# Person 2: Windows Systems, Audio & E2E Fixture
/crates/win-backend/            @handle-p2
/crates/audio/                  @handle-p2
/crates/fixture/                @handle-p2
/tests/e2e/                     @handle-p2

# Person 3: Grammar, Safety Gate, Privacy, Models & Benchmarks
/crates/lines/                  @handle-p3
/crates/gate/                   @handle-p3
/crates/privacy/                @handle-p3
/crates/providers/              @handle-p3
/crates/decide/                 @handle-p3
/crates/live/                   @handle-p3
/crates/point/                  @handle-p3
/benchmarks/                    @handle-p3
/BENCHMARKS.md                  @handle-p3
/SECURITY.md                    @handle-p3

# Person 4: Tauri Desktop, SolidJS UI, Assets, CI, Packaging & Docs
/apps/desktop/                  @handle-p4
/assets/                        @handle-p4
/.github/workflows/             @handle-p4
/deny.toml                      @handle-p4
/scripts/                       @handle-p4
/docs/                          @handle-p4

# Shared dependency lockfiles (joint review)
/Cargo.toml                     @handle-p1 @handle-p4
/Cargo.lock                     @handle-p1 @handle-p4
```

---

## 6. First Week Action Checklist (Day 1 -> Day 5)

- [ ] **All 4:** Agree on real GitHub handles for P1–P4, install pinned Rust + Node/pnpm + WebView2/Build Tools, set `$env:CARGO_TARGET_DIR = "C:\ht"`
- [ ] **P1:** Push initial repo scaffold (`Cargo.toml`, `rust-toolchain.toml`, `LICENSE`, `NOTICE`, `protocol/helldive-protocol.v1.json`, `crates/protocol`, stub traits + mock `InProcessBus`)
- [ ] **P2:** Stand up `crates/win-backend` (`fakes.rs` + DPI v2 `winlist.rs` prototype) and bare `helldive-fixture.exe` window
- [ ] **P3:** Stand up `crates/lines` (first 10 verbs + instant scroll parser) + `crates/gate` (Windows deny skeleton + unit test runner) + `crates/providers/fake`
- [ ] **P4:** Stand up `apps/desktop` (Tauri v2 + SolidJS + Tailwind v4 window opening cleanly with tray icon), `deny.toml`, `.github/CODEOWNERS`, and initial `ci.yml`
- [ ] **Day 5 Friday Sync:** All 4 pull `main`, `cargo test --workspace --locked` + `pnpm test/build` + Tauri window launch all green together -> kick off **M1**!
