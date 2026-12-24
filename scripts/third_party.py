"""Regenerate THIRD-PARTY.md offline with Python 3.11+ and a Cargo registry."""

import argparse
import json
import os
from pathlib import Path
import re
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def table(title, rows):
    lines = [f"## {title} ({len(rows)})", "", "| Package | Version | License |", "|---|---|---|"]
    for name, version, license in sorted(rows):
        if not license:
            raise ValueError(f"missing license for {name} {version}")
        lines.append(f"| `{name}` | {version} | {license} |")
    return "\n".join(lines)


def native_dependencies(packages):
    # libsqlite3-sys gates sqlite-wasm-rs on wasm32-unknown-unknown. A shared
    # dependency still belongs in the Windows list if another path reaches it.
    edges = {}
    todo = []
    for p in packages:
        name = p["name"]
        if "source" not in p:
            todo.append(name)
        for dep in p.get("dependencies", []):
            child = dep.split()[0]
            if (name, child) != ("libsqlite3-sys", "sqlite-wasm-rs"):
                edges.setdefault(name, set()).add(child)
    seen = set()
    while todo:
        name = todo.pop()
        if name not in seen:
            seen.add(name)
            todo.extend(edges.get(name, ()))
    return seen


def model_list(root):
    """The facts about models that ship in the program. scripts/models_list.py makes the file."""
    date = json.loads((root / "crates/harewire/src/models.json").read_text("utf-8"))["date"]
    return (
        "## Data (1)\n\n| Data | Version | License |\n|---|---|---|\n"
        f"| [models.dev](https://github.com/anomalyco/models.dev) | {date} | MIT |\n\n"
        "`crates/harewire/src/models.json` holds a part of that list. Copyright (c) 2025 models.dev. The terms are those\n"
        "in [LICENSE](LICENSE), with that copyright line. `harewire models --refresh` fetches the list of today."
    )


def generate(root, registry):
    packages = tomllib.loads((root / "Cargo.lock").read_text("utf-8"))["package"]
    native = native_dependencies(packages)
    rust, wasm, npm = set(), set(), set()
    sqlite = ""
    for p in packages:
        if "source" not in p:
            continue  # workspace member
        name, version = p["name"], p["version"]
        manifest = next((registry / "src").glob(f"*/{name}-{version}/Cargo.toml"), None)
        if manifest:
            info = tomllib.loads(manifest.read_text("utf-8"))["package"]
            if (info["name"], info["version"]) != (name, version):
                raise ValueError(f"wrong package in {manifest}")
            license = info.get("license")
            if name == "libsqlite3-sys":
                header = manifest.parent / "sqlite3/sqlite3.h"
                match = re.search(r'#define SQLITE_VERSION\s+"([^"]+)"', header.read_text("utf-8"))
                if not match:
                    raise ValueError("cannot identify the bundled SQLite version")
                sqlite = f"\n\nHarewire uses the copy of SQLite {match[1]} bundled with `libsqlite3-sys`. SQLite is in the public domain."
        elif name in native:
            raise ValueError(f"missing Cargo.toml for {name} {version}. Check --registry.")
        else:
            license = "Unverified (manifest absent from the offline cache)"
        (rust if name in native else wasm).add((name, version, license))

    lock = json.loads((root / "adapters/pi/package-lock.json").read_text("utf-8"))
    for location, p in lock["packages"].items():
        if location:  # skip the adapter itself
            name = p.get("name") or location.rsplit("node_modules/", 1)[-1]
            npm.add((name, p["version"], p.get("license")))

    sections = [
        "# Third-party software",
        "The Rust list includes build and transitive dependencies from `Cargo.lock`.\n"
        "Licenses come from the matching Cargo manifests. The pi adapter is optional.\n"
        "Its packages and licenses come from `adapters/pi/package-lock.json`." + sqlite,
        table("Rust dependencies for Windows", rust),
    ]
    if wasm:
        sections.extend([
            table("WebAssembly only", wasm),
            "These entries reach the lockfile through `sqlite-wasm-rs`. The Windows build does not use them.",
        ])
    sections.extend([
        table("Node packages for the pi adapter", npm),
        model_list(root),
        "## Regenerate this list",
        "Use Python 3.11 or later. From the repository root, point the script at the Cargo registry\n"
        "that holds the unpacked crates. It reads local files only. Add `--check` to compare without writing.",
        '```powershell\npython scripts/third_party.py --registry "$HOME\\.cargo\\registry"\n```',
    ])
    return "\n\n".join(sections) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    home = Path(os.environ.get("CARGO_HOME", ROOT / ".toolchain/cargo"))
    parser.add_argument("--registry", type=Path, default=home / "registry")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    output = ROOT / "THIRD-PARTY.md"
    try:
        text = generate(ROOT, args.registry)
        if args.check:
            if output.read_text("utf-8") != text:
                raise SystemExit("THIRD-PARTY.md is out of date")
        else:
            output.write_text(text, encoding="utf-8", newline="\n")
    except (OSError, ValueError, KeyError) as error:
        raise SystemExit(str(error)) from error
