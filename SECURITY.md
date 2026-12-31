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

Checked against `origin/main` commit **`162cae1`** (pre-release `0.1.0`). Only protections on `origin/main` are listed below.

Labels:
- **Enforced** — traced from a live desktop entry point in `apps/desktop/src-tauri/src/lib.rs` to the enforcing code.
- **Partial** — wired in the live app, but with incomplete context, fallback behavior, or coverage not verified across every path.
- **Built but not called** — implemented and unit-tested in a library crate, with no live desktop caller yet.
- **Not built** — absent from `origin/main`.

| Protection | Status | Evidence / Entry-point trace |
| :--- | :--- | :--- |
| Safety gate (Layers 1–4) | **Partial** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1339, 1459` → `crates/brain/src/async_planner.rs:621` → `crates/gate/src/layers.rs` (see open issues below) |
| Safety-gate `Click`/`MouseHoldOrDrag` non-empty element, `HoldKey`, & `Open` rules | **Built but not called** | Implemented in `crates/gate/src/layers.rs` (with Unicode format-char, path, extension, and compound-key hardening); `crates/brain/src/async_planner.rs:188-214` does not yet construct `ActionKind::HoldKey` or `ActionKind::Open` |
| Repeat-send guard | **Built but not called** | `crates/gate/src/layers.rs` (`evaluate_with_context` / `SendHistory`; live loop calls plain `evaluate` at `async_planner.rs:246`) |
| Fast-path approval tier | **Built but not called** | `crates/gate/src/layers.rs` (`evaluate_fast_path`; no caller in `crates/brain` or `apps/desktop`) |
| `Guide` mode command allowlist | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1339, 1459` → `crates/brain/src/async_planner.rs:610` (`check_guide_command`) |
| `Guide` mode instant-command check | **Built but not called** | `crates/lines/src/guide.rs` (`check_guide_instant`; no caller in `crates/brain` or `apps/desktop`) |
| Draw limits (`DrawLimiter`) | **Built but not called** | `crates/lines/src/draw.rs` (no caller in `crates/brain` or `apps/desktop`) |
| `open` target validator | **Partial** | Called during parsing at `crates/lines/src/parser.rs:1075` with `private_mode` hardcoded to `false` (and by `ActionKind::Open` in `crates/gate/src/layers.rs`) |
| Secret & typed-text redaction in logs & task history | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:125, 231` → `commands.rs:1240` → `runtime.rs:1459` → `crates/brain/src/async_planner.rs:78`, `apps/desktop/src-tauri/src/brain_log.rs:235`, `crates/storage/src/sqlite.rs:241` |
| Write-only Windows Credential Manager | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:237-238` → `commands.rs:158, 1370, 1386` (`Win32CredentialStore` in `crates/privacy/src/win_credman.rs`) |
| Capture exclusion for HellDive windows (`WDA_EXCLUDEFROMCAPTURE`) | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:135` → `win32_windows.rs:11, 20` (all 5 windows) |
| Password-manager occlusion & fail-closed frame drop | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1416` → `crates/win-backend/src/capture.rs:644, 723, 850` (`reconcile_before_after`) |
| Browser focused-password-field frame hold | **Partial** | `apps/desktop/src-tauri/src/runtime.rs:620` calls `helldive_win_backend::is_browser_password_focused` (`crates/win-backend/src/uia_com.rs:40`); depends on UIA exposing the focused control as a password field |
| Sensitive-window UIA exclusion | **Partial** | `runtime.rs:1422-1423` constructs `Win32UiaComBackend` / `Win32AxBackend` (`crates/win-backend/src/uia_com.rs:204`, `uia.rs:305`); full coverage across every UIA query path not verified |
| Private-mode blocked executable check | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:234` → `commands.rs:713` (`check_private_target_exe`) |
| PID-reuse check | **Partial** | `runtime.rs:1425` constructs `Win32InputBackend` (`crates/win-backend/src/executor.rs:529` calls `detect_pid_reuse`); full coverage across every action path not verified, and `crates/privacy/src/private_mode.rs` (`verify_live_process` / `verify_bound_process`) is not called |
| Global kill switch (`Esc×2`), synthetic event tag, & UIPI warning | **Partial** | `apps/desktop/src-tauri/src/lib.rs:147` → `lib.rs:41` (`Win32HookBackend::start`); Drive mode refuses to start without hooks (`runtime.rs:1273`), while hook startup failures do not block app launch |
| Single-agent acting lock (`ActingLock`) | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1339, 1459` → `crates/brain/src/async_planner.rs:296` |
| HTTP redirect blocking (`Policy::none()`) & origin-bound API keys | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1040, 1404` → `crates/providers/src/http.rs:210` |
| Per-provider/host `consent.json` & Ollama `/api/tags` locality lookup | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:231, 236` → `commands.rs:1240, 1325` → `runtime.rs:809, 1344, 1370` (`record_consent`, `lookup_ollama_locality`, `check_egress`; non-Ollama providers pass `OllamaLocality::Local` at `runtime.rs:1355`) |
| Unified egress gate (`check_egress` / `require_egress`) | **Partial** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1370` calls `helldive_privacy::check_egress` (`crates/privacy/src/egress.rs`), currently with hardcoded `RequestSource::Interactive`, `keep_local: true`, `PlannerLocality::Unknown`, empty allowlists, and `only_named_hosted: false`; `require_egress` is not called yet |
| Local heuristic decider (`LocalDecider`) | **Enforced** | `apps/desktop/src-tauri/src/lib.rs:231` → `commands.rs:1240` → `runtime.rs:1304` |
| Untrusted CWD config blocklist (`CWD_CONFIG_UNTRUSTED`) | **Built but not called** | `crates/config/src/lib.rs:43` (CLI/server not built yet) |
| Codex CLI bridge, `server`/`cli`/`mcp` (HMAC handshake, MCP Bearer auth), hosted deciders, cloud STT/TTS, Live mode, pointer lane, browser-extension DOM password masking | **Not built** | Absent from `origin/main` (`apps/desktop/src-tauri/src/runtime.rs:201, 750` explicitly report Codex bridge unavailable) |

**Updater network note:** When update checks or installs run, the Tauri updater plugin (`apps/desktop/src-tauri/src/lib.rs:120, 250-251`, `commands.rs:1828, 1853`, `tauri.conf.json:85-86`) contacts GitHub (`https://github.com/isitOmYESITIS/HellDive/releases/latest/download/latest.json`).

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
- Some actions are checked with incomplete target context, so target-specific checks cannot always inspect what is being acted on.
- Some action categories fall through to a generic check rather than receiving rules tailored to their behavior.
- Text forwarded for execution can diverge from what the user or model intended when a redacted form is passed instead, and execution mode or frame-freshness details are not always preserved.
- A refused or failed step does not always stop later steps in the same reply.
- Live history and window/focus context are not yet connected to safety checks, so repeat-send protection and context-dependent rules cannot evaluate against live state.

## Scope Limitations

- Any process running under the **same Windows user account** can read generic entries stored in Windows Credential Manager; HellDive does not defend against a compromised local user session.
- HellDive collects **zero remote telemetry** and ships no analytics SDK.
