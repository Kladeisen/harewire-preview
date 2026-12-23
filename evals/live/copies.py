"""How long a copy takes and how much disk it needs. No model, no network.

    python evals/live/copies.py target/release/harewire.exe

One folder with 5,000 files, one with a file of 500 MB, with the usual limits and with limits that let it in.
Everything is made in target/copies and removed again.
"""

import os
import random
import shutil
import subprocess
import sys
import time
from pathlib import Path

CONFIG = """
[loop]
use = "loop.scripted"
config = { steps = [{ tool = "file.write", args = { path = "new.txt", content = "x" } }, { say = "done" }] }
[policy]
use = "policy.grants"
[store]
use = "store.sqlite"
config = { path = ".harewire/runs.db" }
[snapshot]
use = "snapshot.local"
config = { path = ".harewire/files.db"%s }
[[tool]]
use = "file.write"
"""
MB = 1 << 20


def many(folder: Path) -> None:
    dice = random.Random(1)
    for i in range(5000):
        at = folder / f"part{i % 50}" / f"deep{i % 7}"
        at.mkdir(parents=True, exist_ok=True)
        (at / f"file{i}.txt").write_bytes(dice.randbytes(dice.choice([200, 2000, 8000, 20000])))


def big(folder: Path) -> None:
    dice = random.Random(2)
    with open(folder / "big.bin", "wb") as f:
        for _ in range(500):
            f.write(dice.randbytes(MB))
    (folder / "small.txt").write_text("small")


def weigh(folder: Path) -> int:
    return sum(p.stat().st_size for p in folder.rglob("*") if p.is_file()) if folder.exists() else 0


def main() -> None:
    exe = Path(sys.argv[1]).resolve()
    root = Path(__file__).resolve().parents[2] / "target" / "copies"
    shutil.rmtree(root, ignore_errors=True)
    wide = ", max_file_mb = 600, max_total_mb = 2000"
    for name, fill, limits in [("5,000 files", many, ""), ("500 MB file", big, ""), ("500 MB file, let in", big, wide)]:
        project, home = root / "p", root / "h"
        project.mkdir(parents=True)
        fill(project)
        (project / "harewire.toml").write_text(CONFIG % limits)
        env = {**os.environ, "HAREWIRE_HOME": str(home)}
        print(f"\n{name}: {weigh(project) / MB:.0f} MB")

        def call(what: str, *args: str) -> None:
            began = time.perf_counter()
            ran = subprocess.run([exe, *args], cwd=project, env=env, capture_output=True, text=True, encoding="utf-8")
            took = time.perf_counter() - began
            size = lambda p: f"{weigh(p) / MB:.0f} MB"
            print(f"  {what:<34}{took:6.1f} s   copies {size(home / 'copies'):>7}   remembered {size(project / '.harewire'):>7}")
            said = [line for line in ran.stderr.splitlines() if "Not in the copy" in line or line.startswith("harewire:")]
            print("".join(f"      {line.strip()}\n" for line in said), end="")

        allow = ["--trust", "--allow", "file.write"]
        call("a run in the project, the first", *allow, "write a file")
        call("a run in the project, the second", *allow, "write a file")
        call("a run in a copy", "--copy", *allow, "write a file")
        call("a fork of the first run", "fork", "1", *allow)
        call("all copies removed", "copies", "--remove", "all")
        shutil.rmtree(root)


main()
