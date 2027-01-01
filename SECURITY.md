# Security Policy

## Supported Versions

| Version | Supported |
| :--- | :--- |
| `0.1.x` (pre-release `main`) | Yes |

## Reporting a Vulnerability

Please **do not** disclose security vulnerabilities in public issues.

1. **Private advisories (preferred):** Open a draft advisory under the repository's **Security → Advisories → Report a vulnerability** page on GitHub:
   `https://github.com/isitOmYESITIS/HellDive/security/advisories/new`
2. **Non-sensitive safety-gate false negatives:** If a harmless command or known rule pattern was missed without exposing credentials or an active exploit, you may use the [Safety False-Negative issue template](.github/ISSUE_TEMPLATE/safety_false_negative.yml).

## In-Scope Security Areas

- **Safety gate bypasses** (`crates/gate`, `crates/lines`, `crates/brain`) — obfuscation, `target_app` vs `frontmost_exe` mismatches, `Guide`-mode mutation leaks, or ReDoS backtracking issues.
- **Credential & secret exposure** (`crates/privacy`, `apps/desktop/src-tauri`) — Windows Credential Manager leaks, redaction gaps in `brain.log` / `tasks.sqlite` / `runs/*.jsonl`, or IPC returning raw secrets.
- **Screen capture & password masking** (`crates/win-backend`, `crates/privacy/src/occlusion.rs`) — unmasked password managers, `Credential Manager`, or `ES_PASSWORD` field reads.
- **Input isolation & kill switch** (`crates/win-backend`) — `Esc×2` failures, `HELLDIVE_EVENT_TAG` spoofing, PID-reuse bypasses, or Private-mode host leaks.
- **Supply chain & endpoints** (`crates/config`, `crates/providers`, `.github/workflows/`) — URL/proxy bypasses, redirect key leaks, or unpinned workflow actions.

## Response Expectations

- HellDive is maintained by a small open-source team. We aim to acknowledge private reports within **72 hours** and share a triage update or patch plan within **7 days**.
- Please never attach real API keys, passwords, or private screenshots to a report. Use synthetic canary strings instead.

## Current protection status

Checked against `main` commit **`0cf2d70`** plus the `feat/safety-wiring-cli-docs` changes (pre-release `0.1.0`). Only protections present in this workspace are listed below.

Labels:
- **Enforced** — traced from a live desktop entry point in `apps/desktop/src-tauri/src/lib.rs` to the enforcing code.
- **Partial** — wired in the live app, but with incomplete context, fallback behavior, or coverage not verified across every path.
- **Built but not called** — implemented and unit-tested in a library crate, with no live desktop caller yet.
- **Not built** — absent from this repository.

| Protection | Status | Evidence / Entry-point trace |
| :--- | :--- | :--- |
| Safety gate (Layers 1–4) | **Partial** | `apps/desktop/src-tauri/src/lib.rs` → `commands.rs` → `runtime.rs` → `crates/brain/src/async_planner.rs` → `crates/gate/src/layers.rs` (hardened with shared key/modifier aliases `H1`, tightened payment matcher `H2`, shared invisible-format list `H3`, raw un-normalized safe-command allowlist `M2`, and backout metadata contradiction check `M4`; see open issues below) |
| Safety-gate `Click`/`MouseHoldOrDrag` non-empty element, `HoldKey`, & `Open` rules | **Partial** | Implemented in `crates/gate/src/layers.rs`; `crates/brain/src/async_planner.rs:300, 310` now constructs `ActionKind::HoldKey` and `ActionKind::Open` (with `private_mode` and `is_known_browser`), while `element` metadata from live UIA is still passed as `None` |
| Repeat-send guard | **Partial** | `crates/brain/src/async_planner.rs:260, 385` now calls `evaluate_with_context` with session `SendHistory` and `EvalContext`; live outgoing-message hashes are not yet recorded into `SendHistory` |
| Fast-path approval tier | **Partial** | `crates/brain/src/async_planner.rs:255, 357` calls `evaluate_fast_path` when `gate_cfg.risk_fast_path` is enabled (disabled by default) |
| `Guide` mode command allowlist | **Enforced** | `apps/desktop/src-tauri/src/lib.rs` → `commands.rs` → `runtime.rs` → `crates/brain/src/async_planner.rs:784` (`check_guide_command`) |
| `Guide` mode instant-command check | **Built but not called** | `crates/brain/src/async_planner.rs:196` exports `check_instant_command_safety` (calling `check_guide_instant` first, tested at `async_planner.rs:1724`, currently hardcoding `private_mode: false`); no live desktop instant-command caller yet |
| Draw limits (`DrawLimiter`) | **Enforced** | `crates/brain/src/async_planner.rs:514, 537, 795` (`begin_turn` per turn, `check_and_record` fails closed with `draw_limit_exceeded`) |
| `open` target validator | **Enforced** | `crates/brain/src/async_planner.rs:613` passes `private_mode` into `LineParser::with_private_mode` (`crates/lines/src/parser.rs:337, 500, 1119` → `validate_open_target`); `check_instant_command_safety` still passes `private_mode: false` |
| Secret & typed-text redaction in logs & task history | **Enforced** | `apps/desktop/src-tauri/src/brain_log.rs`, `crates/storage/src/sqlite.rs`, and `crates/lines` (`H16` records typed text even on invalid id/overflow/invalid escapes) |
| Write-only Windows Credential Manager | **Enforced** | `apps/desktop/src-tauri/src/lib.rs` → `commands.rs` (`Win32CredentialStore` in `crates/privacy/src/win_credman.rs`) |
| Capture exclusion for HellDive windows (`WDA_EXCLUDEFROMCAPTURE`) | **Enforced** | `apps/desktop/src-tauri/src/win32_windows.rs` (all 5 windows) |
| Password-manager occlusion & fail-closed frame drop | **Enforced** | `apps/desktop/src-tauri/src/runtime.rs` → `crates/win-backend/src/capture.rs` (`reconcile_before_after`) |
| Browser focused-password-field frame hold | **Partial** | `apps/desktop/src-tauri/src/runtime.rs` calls `helldive_win_backend::is_browser_password_focused`; depends on UIA exposing the focused control as a password field |
| Sensitive-window UIA exclusion | **Partial** | `Win32UiaComBackend` / `Win32AxBackend` exclude sensitive windows; full coverage across every UIA query path not verified |
| Private-mode blocked executable check | **Enforced** | `commands.rs` (`check_private_target_exe`) and `runtime.rs` (`filter_private_candidate`) |
| PID-reuse check | **Partial** | `Win32InputBackend` runs `detect_pid_reuse` against the bound `TargetIdentity`; `resolve_target_identity` at `runtime.rs:1167` calls `verify_bound_process(&identity, Some(&identity))` only as a bind-time sanity check (nonzero PID & allowed exe) — full coverage across every action path not verified |
| Global kill switch (`Esc×2`), synthetic event tag, & UIPI warning | **Partial** | `Win32HookBackend::start`; Drive mode refuses to start without hooks, while hook startup failures do not block app launch |
| Single-agent acting lock (`ActingLock`) | **Enforced** | `crates/brain/src/async_planner.rs` |
| HTTP redirect blocking (`Policy::none()`) & origin-bound API keys | **Enforced** | `crates/providers/src/http.rs` (keyed `OllamaProvider` also requires `key_bound_origin` per `H12`) |
| Per-provider/host `consent.json` & Ollama `/api/tags` locality lookup | **Enforced** | `runtime.rs` (`record_consent`, `lookup_ollama_locality`, `check_egress`; non-Ollama providers pass `OllamaLocality::Local`) |
| Unified egress gate (`check_egress` / `require_egress`) | **Partial** | `apps/desktop/src-tauri/src/runtime.rs:1401-1419` now reads `keepLocal` (default `true`) and `onlyNamedHosted` (default `false`) from `settings`; `RequestSource::Interactive`, `PlannerLocality::Unknown`, and empty allowlists remain hardcoded |
| Local & hosted deciders (`LocalDecider`, `StructuredDecider`, `GeminiDecider`) | **Partial** | `LocalDecider` is enforced offline (fails closed on unrecognized option labels per `H15`); `crates/cli` wires `gemini-decision:<model>` (via `GEMINI_API_KEY` + `FileConsentStore` + `DeciderEgress`) and `structured:fake:*` — live risky/error API validation for hosted deciders is still pending |
| `crates/server` / `crates/cli` / MCP (`stdio` & HTTP) | **Partial** | `crates/server/src/session_server.rs` implements a loopback (`127.0.0.1`) `owner_hello` mutual-HMAC session server (`1 MiB` line cap) over `OwnerSessionGate` + `ClientBusHandle`; `crates/cli` adds `bench`, `mcp` (Bearer-protected `--http` or `--stdio` using fail-closed `CliMcpBackend` with live OS actuation disabled), `serve`, `speech-model`, and `update` |
| `crates/live` & `crates/point` guardrails | **Built but not called** | Offline-ready traits & safety helpers (`same_vendor_fallback`, UIA-first grounding, `wss://`/loopback URL validation, `GuardBox` & press/time caps); live vendor WebSocket transports are not built yet |
| Untrusted CWD config blocklist (`CWD_CONFIG_UNTRUSTED`) | **Built but not called** | `crates/config/src/lib.rs` (desktop does not load repo-local CWD configs) |
| Codex CLI bridge, live `live`/`point` vendor transports, browser-extension DOM password masking | **Not built** | Absent from this repository |

**Updater network note:** When update checks or installs run, the Tauri updater plugin (`apps/desktop/src-tauri/src/lib.rs`, `commands.rs`, `tauri.conf.json`) contacts GitHub (`https://github.com/isitOmYESITIS/HellDive/releases/latest/download/latest.json`).

### Known limits

- **Safety gate (`crates/gate/src/lib.rs`):**
  - Web terminals inside browsers can receive ordinary text that does not resemble a blocked command.
  - Safe-listed `git` commands can still run hooks, external diff helpers, or pagers from repository or global git config.
  - Ordinary prose typed into `explorer.exe` may ask or be denied because Explorer is treated as a command context.
  - Non-Latin scripts and phonetic/abbreviated Hinglish are not matched.
  - Indirect or contextual negation without explicit risk trigger verbs is not caught.
  - Unlabeled send controls (such as icon-only buttons) and `Enter` in unlisted chat apps depend on caller-supplied send flags.
  - Repeat-send accuracy and fast-path eligibility depend on accurate caller-supplied history, hashes, element roles, and modifier state.
  - `ActionKind::Open` allows plain `https://` URLs without queries, fragments, or user info (outside Private mode or inside a verified shared browser), so data can still be encoded in a URL path or subdomain.
- **Privacy & redaction (`crates/privacy/src/lib.rs`):**
  - `Authorization: Basic ...` credentials, CLI flag secrets (such as `--api-key VALUE`), and double-escaped JSON values are missed.
  - Encoded or transformed copies (Base64, hex, double-URL-encoded, reversed, ROT13) and split/partial secrets are missed.
  - Browser-extension password managers and in-page DOM password fields are not covered by window-level occlusion.
  - Unlisted custom password managers, renamed executables, and non-English `"Credential Manager"` window titles are missed.
  - Secrets rendered as pixels inside unrelated apps are not detected (no OCR).
  - Unregistered secrets outside `Bearer`, known key prefixes, and `key=value` syntax are missed.
  - Occlusion math relies on accurate Z-order and opacity metadata from the capture layer.
  - Any program running as the same Windows user account can read generic entries stored in Windows Credential Manager.
- **Consent & egress (`crates/privacy/src/lib.rs`, `consent.rs`, `egress.rs`):**
  - A local proxy listening on loopback can forward prompts and screenshots elsewhere (or misreport local metadata) undetected.
  - For routing gateways (OpenRouter, Vercel AI Gateway), the upstream vendor chosen at response time cannot be checked before sending.
  - Loopback Ollama cloud-alias detection depends on callers performing the `/api/tags` lookup rather than assuming local execution.
  - Callers enforcing `--only-named-hosted` must also avoid silently loading unrequested API keys from the process environment.

### Open integration issues

- Real-input safety enforcement is still incomplete: please stick to dry-run or the test fixture app until these issues are resolved.
- Live UIA element metadata is still passed as `None` into the planner safety gate, so element-specific rules cannot inspect the target control.
- Outgoing-message hashes are not yet recorded into per-session `SendHistory`, and `is_send_action` is not yet populated from live control metadata.
- `check_instant_command_safety` currently hardcodes `private_mode: false` and has no live hotkey caller yet.
- `CliMcpBackend` intentionally disables live OS actuation (`act` refuses) pending end-to-end safety review.
- `settings.json` is capped at `256 KiB` on load and rejects non-regular files; `PlannerLocality::Unknown` and empty allowlists are still passed to `check_egress` in `runtime.rs`.

## Scope Limitations

- Any process running under the **same Windows user account** can read generic entries stored in Windows Credential Manager; HellDive does not defend against a compromised local user session.
- HellDive collects **zero remote telemetry** and ships no analytics SDK.
