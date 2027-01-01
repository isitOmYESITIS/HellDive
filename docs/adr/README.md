# Architecture Decision Records (ADRs)

Concise records of HellDive's locked engineering decisions:

| ID | Title | Status | Summary |
| :--- | :--- | :--- | :--- |
| **ADR-001** | Pure Rust brain + Tauri v2 | Accepted | Single native workspace with in-process Tokio channels (`helldive-protocol::bus::InProcessBus`) and zero bundled Python runtime. |
| **ADR-002** | Windows-only scope | Accepted | Targets Windows 10 (2004+) & Windows 11 (`x86_64-pc-windows-msvc`); `aarch64` evaluated post-v1.0. |
| **ADR-003** | Transparent WebView2 overlay | Accepted | Click-through overlay uses `WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_NOACTIVATE` + `WDA_EXCLUDEFROMCAPTURE` with dynamic hover hit-testing (`Set<string>` ID tracking); Direct2D remains an optional future fallback. |
| **ADR-004** | Zero vendor SDKs | Accepted | Uses thin `reqwest` (rustls) adapters with `Policy::none()`, origin-bound keys (`KeyOrigin`), and custom SSE/NDJSON parsers. |
| **ADR-005** | Zero remote telemetry | Accepted | No analytics SDKs; opt-in local JSONL logs only under `%LOCALAPPDATA%\HellDive\runs\`, scrubbed of secrets and typed text. |
| **ADR-006** | Clean-room Apache-2.0 | Accepted | Built independently from scratch under Apache-2.0 (asset exceptions documented in `THIRD_PARTY_NOTICES.md`). |
| **ADR-007** | WiX MSI + NSIS installers | Accepted | Ships both NSIS (fast consumer install) and WiX MSI (enterprise/GPO deployment) via `tauri.conf.json`. |
| **ADR-008** | Fail-closed safety & offline tests | Accepted | Monotonic `Deny > Ask > Allow` gate, fail-closed deciders/egress/hooks, and offline-first unit test suites (`fixture_e2e.rs` gated `--ignored`). |
