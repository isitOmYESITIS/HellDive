# HellDive

**Open-source, model-agnostic, privacy-first Windows alternative to OpenAI Skydive.**

Built cleanly from scratch in **pure Rust + Tauri v2 + SolidJS + Tailwind CSS v4** — targeting **Windows 10 (2004+) & Windows 11 (`x86_64`)**. No bundled Python runtime. Zero remote telemetry. Licensed under **Apache-2.0**.

> **Status:** Planning phase — repository initialized with the master plan and 4-person team split.

## Documents

- [HELLDIVE_PLAN.md](./HELLDIVE_PLAN.md) — Complete engineering, safety, voice, Tauri v2 GUI, installer (WiX MSI + NSIS), CI/CD, and launch plan.
- [TEAM_SPLIT.md](./TEAM_SPLIT.md) — Balanced 4-person ownership split, parallel M0–M5 milestone matrix, integration rules, and starter `CODEOWNERS`.

## Planned Stack

- **Platform:** Windows 10 (2004+) / Windows 11 (`x86_64`)
- **Backend / Brain:** Pure Rust (`tokio`, `Windows.Graphics.Capture` + D3D11, UI Automation, paced `SendInput`, `WH_KEYBOARD_LL`/`WH_MOUSE_LL`, WASAPI)
- **Desktop GUI:** Tauri v2 + SolidJS + TypeScript + Vite + Tailwind CSS v4
- **Installers:** WiX MSI & NSIS
- **License:** Apache-2.0
