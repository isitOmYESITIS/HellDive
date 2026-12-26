#!/usr/bin/env python3
"""Generate THIRD_PARTY_NOTICES.md from HellDive's lockfiles and asset attributions.

Usage:
    python scripts/gen_licenses.py

Reads (all locked, no network access required when caches are populated):
  - Cargo.lock (root Rust workspace)
  - apps/desktop/src-tauri/Cargo.lock (independent Tauri v2 Rust workspace)
  - apps/desktop/package-lock.json (SolidJS/Vite npm dependencies; falls back
    to apps/desktop/<pkg_path>/package.json when a lockfile entry omits license)
  - apps/desktop/public/cursors/{ATTRIBUTION.txt,LICENSE-GPL3.txt} (GPL-3.0 cursors)
  - apps/desktop/public/fonts/OFL.txt (SIL Open Font License 1.1, JetBrains Mono)

Requires only the Python standard library and `cargo`.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
from collections import Counter
from dataclasses import dataclass
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
OUTPUT_PATH = REPO_ROOT / "THIRD_PARTY_NOTICES.md"
ROOT_CARGO_TOML = REPO_ROOT / "Cargo.toml"
TAURI_CARGO_TOML = REPO_ROOT / "apps" / "desktop" / "src-tauri" / "Cargo.toml"
NPM_LOCKFILE = REPO_ROOT / "apps" / "desktop" / "package-lock.json"
CURSORS_DIR = REPO_ROOT / "apps" / "desktop" / "public" / "cursors"
FONTS_DIR = REPO_ROOT / "apps" / "desktop" / "public" / "fonts"


@dataclass(frozen=True)
class DepEntry:
    name: str
    version: str
    license: str
    scope: str
    repository: str
    notice_files: str = ""


def run_cargo_metadata(manifest_path: Path) -> list[DepEntry]:
    cmd = [
        "cargo",
        "metadata",
        "--locked",
        "--format-version",
        "1",
        "--manifest-path",
        str(manifest_path),
    ]
    proc = subprocess.run(
        cmd,
        cwd=REPO_ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"cargo metadata failed for {manifest_path.relative_to(REPO_ROOT)}:\n{proc.stderr.strip()}"
        )

    data = json.loads(proc.stdout)
    workspace_members = set(data.get("workspace_members", []))
    entries: list[DepEntry] = []

    for pkg in data.get("packages", []):
        if pkg.get("id") in workspace_members or pkg.get("source") is None:
            continue
        lic = pkg.get("license")
        if isinstance(lic, str) and lic.strip():
            license_str = lic.strip()
        elif pkg.get("license_file"):
            license_str = f"CUSTOM ({pkg['license_file']})"
        else:
            license_str = "UNKNOWN"
        repo = pkg.get("repository") or ""
        entries.append(
            DepEntry(
                name=pkg["name"],
                version=pkg["version"],
                license=license_str,
                scope="crate",
                repository=repo.strip(),
            )
        )

    entries.sort(key=lambda e: (e.name.lower(), e.version, e.license))
    return entries


def normalize_npm_license(raw: object) -> str | None:
    if isinstance(raw, str) and raw.strip():
        return raw.strip()
    if isinstance(raw, dict):
        lic_type = raw.get("type")
        if isinstance(lic_type, str) and lic_type.strip():
            return lic_type.strip()
    if isinstance(raw, list):
        parts = [p for item in raw if (p := normalize_npm_license(item))]
        if parts:
            return " OR ".join(parts)
    return None


def read_npm_lockfile(lock_path: Path) -> list[DepEntry]:
    data = json.loads(lock_path.read_text(encoding="utf-8"))
    packages = data.get("packages")
    if not isinstance(packages, dict):
        raise RuntimeError(
            f"{lock_path.relative_to(REPO_ROOT)} does not contain a v2/v3 `packages` map"
        )

    desktop_dir = lock_path.parent
    merged: dict[tuple[str, str], DepEntry] = {}

    for pkg_path, info in packages.items():
        if pkg_path == "" or not isinstance(info, dict):
            continue
        name = info.get("name")
        if not name:
            marker = "node_modules/"
            idx = pkg_path.rfind(marker)
            name = pkg_path[idx + len(marker) :] if idx != -1 else pkg_path
        version = str(info.get("version") or "UNKNOWN")
        lic = normalize_npm_license(info.get("license")) or normalize_npm_license(
            info.get("licenses")
        )
        if not lic:
            pkg_json = desktop_dir / pkg_path / "package.json"
            if pkg_json.is_file():
                meta = json.loads(pkg_json.read_text(encoding="utf-8"))
                lic = normalize_npm_license(meta.get("license")) or normalize_npm_license(
                    meta.get("licenses")
                )
        license_str = lic or "UNKNOWN"
        scope = "dev" if info.get("dev") else "runtime"
        key = (name, version)
        existing = merged.get(key)
        if existing is None:
            merged[key] = DepEntry(
                name=name,
                version=version,
                license=license_str,
                scope=scope,
                repository="",
            )
        elif existing.scope == "dev" and scope == "runtime":
            merged[key] = DepEntry(
                name=name,
                version=version,
                license=existing.license if existing.license != "UNKNOWN" else license_str,
                scope="runtime",
                repository="",
            )

    entries = list(merged.values())
    entries.sort(key=lambda e: (e.name.lower(), e.version, e.license))
    return entries


def load_cursor_assets() -> list[DepEntry]:
    attr_file = CURSORS_DIR / "ATTRIBUTION.txt"
    lic_file = CURSORS_DIR / "LICENSE-GPL3.txt"
    if not attr_file.is_file() or not lic_file.is_file():
        raise RuntimeError("Missing cursor attribution or LICENSE-GPL3.txt in public/cursors")
    png_count = len(list(CURSORS_DIR.glob("*.png")))
    return [
        DepEntry(
            name=f"Google Cursor rasterized PNG assets ({png_count} files in apps/desktop/public/cursors/)",
            version="ful1e5/Google_Cursor",
            license="GPL-3.0",
            scope="asset",
            repository="https://github.com/ful1e5/Google_Cursor",
            notice_files="`apps/desktop/public/cursors/ATTRIBUTION.txt`, `apps/desktop/public/cursors/LICENSE-GPL3.txt`",
        )
    ]


def load_font_assets() -> list[DepEntry]:
    ofl_file = FONTS_DIR / "OFL.txt"
    if not ofl_file.is_file():
        raise RuntimeError("Missing OFL.txt in apps/desktop/public/fonts")
    woff2_count = len(list(FONTS_DIR.glob("*.woff2")))
    return [
        DepEntry(
            name=f"JetBrains Mono font files ({woff2_count} `.woff2` files in apps/desktop/public/fonts/)",
            version="2.304",
            license="OFL-1.1",
            scope="asset",
            repository="https://github.com/JetBrains/JetBrainsMono",
            notice_files="`apps/desktop/public/fonts/OFL.txt`",
        )
    ]


def md_escape(text: str) -> str:
    return text.replace("|", "\\|").replace("\n", " ").strip()


def format_dep_table(entries: list[DepEntry], include_scope: bool = False) -> list[str]:
    if include_scope:
        lines = [
            "| Package | Version | Scope | License |",
            "| --- | --- | --- | --- |",
        ]
        for e in entries:
            lines.append(
                f"| `{md_escape(e.name)}` | `{md_escape(e.version)}` | {e.scope} | {md_escape(e.license)} |"
            )
        return lines

    lines = [
        "| Crate | Version | License | Repository |",
        "| --- | --- | --- | --- |",
    ]
    for e in entries:
        repo_cell = md_escape(e.repository) if e.repository else "-"
        lines.append(
            f"| `{md_escape(e.name)}` | `{md_escape(e.version)}` | {md_escape(e.license)} | {repo_cell} |"
        )
    return lines


def render_markdown(
    root_crates: list[DepEntry],
    tauri_crates: list[DepEntry],
    npm_packages: list[DepEntry],
    assets: list[DepEntry],
) -> str:
    all_entries = root_crates + tauri_crates + npm_packages + assets
    summary = Counter(e.license for e in all_entries)
    unknowns = [e for e in all_entries if e.license == "UNKNOWN" or e.license.startswith("CUSTOM")]
    copyleft = [
        e for e in all_entries if re.search(r"\b(?:A?GPL)\b", e.license, re.IGNORECASE)
    ]
    lgpl_optional = [
        e
        for e in all_entries
        if "LGPL" in e.license.upper() and e not in copyleft
    ]
    asset_word = "entry" if len(assets) == 1 else "entries"

    out: list[str] = [
        "# Third-Party Notices (License Inventory)",
        "",
        "> **Note:** This file is a **third-party license inventory** generated from HellDive's",
        "> lockfiles and bundled asset attributions. It does **not** yet include the full license",
        "> texts or per-package copyright notices that a release distribution may need.",
        "",
        "Generated reproducibly by running:",
        "",
        "```powershell",
        "python scripts/gen_licenses.py",
        "```",
        "",
        "Sources:",
        "",
        f"- Root Rust workspace (`Cargo.lock`): **{len(root_crates)}** third-party crate entries",
        f"- Tauri desktop Rust workspace (`apps/desktop/src-tauri/Cargo.lock`): **{len(tauri_crates)}** third-party crate entries",
        f"- Desktop npm dependencies (`apps/desktop/package-lock.json`): **{len(npm_packages)}** package entries",
        f"- Bundled third-party assets (`apps/desktop/public/cursors/`, `apps/desktop/public/fonts/`): **{len(assets)}** {asset_word}",
        "",
        "Internal workspace packages (`helldive-*`) are omitted from the third-party tables.",
        "",
        "## Callouts",
        "",
    ]

    if copyleft:
        out.append("- **Copyleft (GPL/AGPL) items present:**")
        for item in copyleft:
            out.append(
                f"  - {item.name} (`{item.version}`) — **{item.license}**"
                + (f" ({item.repository})" if item.repository else "")
            )
    else:
        out.append("- **Copyleft (GPL/AGPL) items:** none detected.")

    if lgpl_optional:
        out.append("- **Items listing LGPL (check whether MIT/Apache-2.0 option applies):**")
        for item in lgpl_optional:
            out.append(
                f"  - {item.name} (`{item.version}`) — **{item.license}**"
                + (f" ({item.repository})" if item.repository else "")
            )

    if unknowns:
        out.append("- **Unknown / custom-file licenses needing manual review:**")
        for item in unknowns:
            out.append(f"  - `{item.name}` `{item.version}` ({item.scope}) — `{item.license}`")
    else:
        out.append("- **Unknown / custom-file licenses:** none detected.")

    out.extend(
        [
            "",
            "## License Summary",
            "",
            "| License Expression | Entry Count |",
            "| --- | ---: |",
        ]
    )
    for lic, count in sorted(summary.items(), key=lambda kv: (-kv[1], kv[0].lower())):
        out.append(f"| {md_escape(lic)} | {count} |")

    out.extend(
        [
            "",
            "## 1. Root Rust Workspace (`Cargo.lock`)",
            "",
            *format_dep_table(root_crates),
            "",
            "## 2. Tauri Desktop Rust Workspace (`apps/desktop/src-tauri/Cargo.lock`)",
            "",
            *format_dep_table(tauri_crates),
            "",
            "## 3. Desktop npm Dependencies (`apps/desktop/package-lock.json`)",
            "",
            *format_dep_table(npm_packages, include_scope=True),
            "",
            "## 4. Bundled Third-Party Assets",
            "",
            "| Asset | Source / Version | License | Notice / License File |",
            "| --- | --- | --- | --- |",
        ]
    )
    for a in assets:
        out.append(
            f"| {md_escape(a.name)} | [{md_escape(a.version)}]({a.repository}) | **{md_escape(a.license)}** | "
            f"{a.notice_files} |"
        )
    out.extend(
        [
            "",
            "The rasterized cursor PNGs remain under **GPL-3.0** and the JetBrains Mono font files remain under **SIL OFL 1.1**, separate from HellDive's Apache-2.0 source code.",
            "",
        ]
    )
    return "\n".join(out)


def main() -> int:
    try:
        root_crates = run_cargo_metadata(ROOT_CARGO_TOML)
        tauri_crates = run_cargo_metadata(TAURI_CARGO_TOML)
        npm_packages = read_npm_lockfile(NPM_LOCKFILE)
        assets = load_cursor_assets() + load_font_assets()
    except RuntimeError as exc:
        print(f"error: {exc}", file=sys.stderr)
        return 1

    content = render_markdown(root_crates, tauri_crates, npm_packages, assets)
    OUTPUT_PATH.write_text(content, encoding="utf-8", newline="\n")
    print(
        f"Wrote {OUTPUT_PATH.relative_to(REPO_ROOT)}: "
        f"{len(root_crates)} root crates, {len(tauri_crates)} tauri crates, "
        f"{len(npm_packages)} npm packages, {len(assets)} asset group(s)."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
