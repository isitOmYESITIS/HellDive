"""Verify Tauri WiX MSI & NSIS bundle configuration and optional MSI tables.

Usage:
  python scripts/ci/check_msi.py config
  python scripts/ci/check_msi.py tables path/to/HellDive.msi
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TAURI_CONF = ROOT / "apps" / "desktop" / "src-tauri" / "tauri.conf.json"


def check_config() -> int:
    conf = json.loads(TAURI_CONF.read_text(encoding="utf-8"))
    errors: list[str] = []

    bundle = conf.get("bundle", {})
    targets = set(bundle.get("targets", []))
    for req in ("msi", "nsis"):
        if req not in targets:
            errors.append(f"bundle.targets missing {req!r}")

    resources = bundle.get("resources", {})
    for notice in ("LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.md"):
        if notice not in resources.values():
            errors.append(f"bundle.resources missing {notice!r}")

    updater = conf.get("plugins", {}).get("updater", {})
    pubkey = str(updater.get("pubkey", "")).strip()
    if not pubkey:
        errors.append("plugins.updater.pubkey must be configured")
    if "minisign secret" in pubkey.lower() or pubkey.startswith("RWR"):
        errors.append("plugins.updater.pubkey appears to contain a private key!")

    endpoints = updater.get("endpoints", [])
    if not endpoints or any(not str(e).startswith("https://") for e in endpoints):
        errors.append("plugins.updater.endpoints must use HTTPS only")

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    print("OK: bundle targets (msi, nsis), legal resources, and HTTPS updater pubkey verified.")
    return 0


def check_tables(msi_path: Path) -> int:
    if not msi_path.is_file():
        print(f"ERROR: MSI not found: {msi_path}", file=sys.stderr)
        return 1
    msiinfo = shutil.which("msiinfo")
    if not msiinfo:
        print("INFO: msiinfo not installed; verified file exists and size > 0.")
        return 0 if msi_path.stat().st_size > 0 else 1

    out = subprocess.check_output([msiinfo, "tables", str(msi_path)], text=True)
    tables = set(out.split())
    required = {"Component", "Directory", "Feature", "File", "InstallExecuteSequence", "Property", "Shortcut"}
    missing = sorted(required - tables)
    if missing:
        print(f"ERROR: MSI missing expected tables: {missing}", file=sys.stderr)
        return 1
    print(f"OK: verified {len(required)} required MSI tables in {msi_path.name}.")
    return 0


def main() -> int:
    if len(sys.argv) < 2 or sys.argv[1] == "config":
        return check_config()
    if sys.argv[1] == "tables" and len(sys.argv) == 3:
        return check_tables(Path(sys.argv[2]))
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
