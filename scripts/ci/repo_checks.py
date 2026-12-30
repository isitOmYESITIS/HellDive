#!/usr/bin/env python3
"""Offline repository hygiene checks run locally and in GitHub Actions CI.

Checks:
1. Tracked files contain no merge conflict markers.
2. Tracked text files contain no accidental clean-room reference strings or
   obvious non-fake API keys / private key headers.
3. Desktop versions match across package.json, src-tauri/Cargo.toml, and
   src-tauri/tauri.conf.json.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

TEXT_EXTS = {
    ".rs",
    ".ts",
    ".tsx",
    ".js",
    ".jsx",
    ".mjs",
    ".css",
    ".html",
    ".json",
    ".toml",
    ".yml",
    ".yaml",
    ".md",
    ".py",
    ".txt",
    ".ps1",
    ".svg",
}

FORBIDDEN_REF_RE = re.compile(r"freefall|walidboulanouar", re.IGNORECASE)
CONFLICT_RE = re.compile(r"^(<{7} |={7}$|>{7} )", re.MULTILINE)
PRIVATE_KEY_RE = re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----")
AWS_KEY_RE = re.compile(r"\bAKIA[0-9A-Z]{16}\b")
LIVE_TOKEN_RE = re.compile(
    r"\b(?:sk-[A-Za-z0-9_-]{32,}|sk-ant-[A-Za-z0-9_-]{24,}|AIza[0-9A-Za-z_-]{35})\b"
)
UNSAFE_WORKFLOW_RE = re.compile(r"\b(?:pull_request_target|continue-on-error\s*:\s*true)\b")


def tracked_files() -> list[Path]:
    out = subprocess.check_output(["git", "ls-files", "-z"], cwd=ROOT)
    paths: list[Path] = []
    for raw in out.split(b"\x00"):
        if not raw:
            continue
        p = ROOT / raw.decode("utf-8", errors="ignore")
        if p.is_file():
            paths.append(p)
    return paths


def check_text_files(files: list[Path]) -> list[str]:
    errors: list[str] = []
    self_rel = Path("scripts/ci/repo_checks.py")
    for path in files:
        rel = path.relative_to(ROOT)
        if rel == self_rel or path.suffix.lower() not in TEXT_EXTS:
            continue
        if path.stat().st_size > 2 * 1024 * 1024:
            continue
        try:
            text = path.read_text(encoding="utf-8")
        except UnicodeDecodeError:
            continue

        if CONFLICT_RE.search(text):
            errors.append(f"{rel}: contains unresolved merge conflict marker")
        if FORBIDDEN_REF_RE.search(text):
            errors.append(f"{rel}: contains forbidden external repo reference")
        if PRIVATE_KEY_RE.search(text):
            errors.append(f"{rel}: contains private key header")
        if AWS_KEY_RE.search(text):
            errors.append(f"{rel}: contains AWS access key pattern")
        if rel.parts[:2] == (".github", "workflows") and UNSAFE_WORKFLOW_RE.search(text):
            errors.append(f"{rel}: contains forbidden workflow directive")
        for match in LIVE_TOKEN_RE.finditer(text):
            token = match.group(0)
            if "fake" not in token.lower() and "example" not in token.lower():
                errors.append(f"{rel}: contains possible live API key pattern")
    return errors


def check_desktop_version_sync() -> list[str]:
    pkg_ver = json.loads(
        (ROOT / "apps/desktop/package.json").read_text(encoding="utf-8")
    )["version"]
    conf_ver = json.loads(
        (ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8")
    )["version"]
    cargo_text = (ROOT / "apps/desktop/src-tauri/Cargo.toml").read_text(
        encoding="utf-8"
    )
    m = re.search(r'^version\s*=\s*"([^"]+)"', cargo_text, re.MULTILINE)
    if not m:
        return ["apps/desktop/src-tauri/Cargo.toml: missing package version"]
    cargo_ver = m.group(1)

    if len({pkg_ver, conf_ver, cargo_ver}) != 1:
        return [
            f"desktop version mismatch: package.json={pkg_ver}, "
            f"tauri.conf.json={conf_ver}, Cargo.toml={cargo_ver}"
        ]
    return []


def main() -> int:
    files = tracked_files()
    errors = check_text_files(files) + check_desktop_version_sync()
    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1
    print(f"OK: checked {len(files)} tracked files and desktop version sync.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
