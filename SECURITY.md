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

## Scope Limitations

- Any process running under the **same Windows user account** can read generic entries stored in Windows Credential Manager; HellDive does not defend against a compromised local user session.
- HellDive collects **zero remote telemetry** and ships no analytics SDK.
