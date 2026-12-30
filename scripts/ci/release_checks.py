#!/usr/bin/env python3
"""Release validation helpers for HellDive Windows installers.

Commands:
  --verify-tag vX.Y.Z
      Ensures the git tag matches root Cargo.toml, src-tauri/Cargo.toml,
      apps/desktop/package.json, and apps/desktop/src-tauri/tauri.conf.json.

  --stage <msi_dir> <nsis_dir> <out_dir>
      Copies only allowlisted release artifacts (.msi, .exe) into <out_dir>
      and writes SHA256SUMS.

  --verify-sums <dir>
      Validates SHA256SUMS entries and rejects unexpected files in <dir>.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
ALLOWED_EXTS = {".msi", ".exe"}


def read_workspace_version() -> str:
    text = (ROOT / "Cargo.toml").read_text(encoding="utf-8")
    in_ws_pkg = False
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("["):
            in_ws_pkg = s == "[workspace.package]"
            continue
        if in_ws_pkg:
            m = re.match(r'^version\s*=\s*"([^"]+)"', s)
            if m:
                return m.group(1)
    raise ValueError("Missing [workspace.package] version in Cargo.toml")


def read_tauri_cargo_version() -> str:
    text = (ROOT / "apps/desktop/src-tauri/Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', text, re.MULTILINE)
    if not m:
        raise ValueError("Missing package version in apps/desktop/src-tauri/Cargo.toml")
    return m.group(1)


def verify_tag(tag: str) -> int:
    clean = tag.strip()
    if not re.match(r"^v\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?$", clean):
        print(f"ERROR: invalid SemVer tag '{tag}'", file=sys.stderr)
        return 1
    expected = clean[1:]
    versions = {
        "Cargo.toml": read_workspace_version(),
        "apps/desktop/src-tauri/Cargo.toml": read_tauri_cargo_version(),
        "apps/desktop/package.json": json.loads(
            (ROOT / "apps/desktop/package.json").read_text(encoding="utf-8")
        )["version"],
        "apps/desktop/src-tauri/tauri.conf.json": json.loads(
            (ROOT / "apps/desktop/src-tauri/tauri.conf.json").read_text(encoding="utf-8")
        )["version"],
    }
    mismatches = {k: v for k, v in versions.items() if v != expected}
    if mismatches:
        print(f"ERROR: tag {clean} expects {expected}, got mismatches: {mismatches}", file=sys.stderr)
        return 1
    print(f"OK: tag {clean} matches all 4 manifests ({expected}).")
    return 0


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest().upper()


def stage_release(msi_dir: Path, nsis_dir: Path, out_dir: Path) -> int:
    out_dir.mkdir(parents=True, exist_ok=True)
    artifacts: list[Path] = []
    for folder in (msi_dir, nsis_dir):
        if not folder.is_dir():
            print(f"ERROR: missing bundle directory {folder}", file=sys.stderr)
            return 1
        for item in sorted(folder.iterdir()):
            if item.is_file() and item.suffix.lower() in ALLOWED_EXTS:
                dest = out_dir / item.name
                shutil.copy2(item, dest)
                artifacts.append(dest)
    if not artifacts:
        print("ERROR: no .msi or .exe artifacts found to stage", file=sys.stderr)
        return 1

    sums_lines = [f"{sha256_file(p)}  {p.name}" for p in sorted(artifacts, key=lambda p: p.name)]
    (out_dir / "SHA256SUMS").write_text("\n".join(sums_lines) + "\n", encoding="utf-8")
    print(f"OK: staged {len(artifacts)} artifact(s) + SHA256SUMS into {out_dir}")
    return 0


def verify_sums(directory: Path) -> int:
    sums_path = directory / "SHA256SUMS"
    if not sums_path.is_file():
        print(f"ERROR: missing {sums_path}", file=sys.stderr)
        return 1

    expected: dict[str, str] = {}
    for line in sums_path.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^([0-9A-Fa-f]{64})\s+\*?([^\s/\\]+)$", line.strip())
        if not m:
            print(f"ERROR: malformed SHA256SUMS line: {line}", file=sys.stderr)
            return 1
        expected[m.group(2)] = m.group(1).upper()

    actual_files = {p.name for p in directory.iterdir() if p.is_file() and p.name != "SHA256SUMS"}
    if actual_files != set(expected.keys()):
        print(
            f"ERROR: allowlist mismatch; expected {sorted(expected)}, found {sorted(actual_files)}",
            file=sys.stderr,
        )
        return 1

    for name, want_hash in sorted(expected.items()):
        path = directory / name
        if path.suffix.lower() not in ALLOWED_EXTS:
            print(f"ERROR: disallowed release artifact extension: {name}", file=sys.stderr)
            return 1
        got_hash = sha256_file(path)
        if got_hash != want_hash:
            print(f"ERROR: SHA-256 mismatch for {name}: expected {want_hash}, got {got_hash}", file=sys.stderr)
            return 1

    print(f"OK: verified {len(expected)} allowlisted release artifact(s).")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description="HellDive release checks")
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--verify-tag", metavar="TAG")
    group.add_argument("--stage", nargs=3, metavar=("MSI_DIR", "NSIS_DIR", "OUT_DIR"))
    group.add_argument("--verify-sums", metavar="DIR")
    args = parser.parse_args()

    if args.verify_tag:
        return verify_tag(args.verify_tag)
    if args.stage:
        return stage_release(Path(args.stage[0]), Path(args.stage[1]), Path(args.stage[2]))
    return verify_sums(Path(args.verify_sums))


if __name__ == "__main__":
    raise SystemExit(main())
