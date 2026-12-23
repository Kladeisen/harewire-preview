"""Many tries at once in a big folder: do they get in each other's way? No model, no network.

    python evals/live/parallel_tries.py target/release/harewire.exe [files] [at once]

Every try looks at the whole folder before each step, and all of them write to the one snapshot file of the project.
Everything is made in target/parallel-tries and removed again.
"""

import json
import os
import random
import shutil
import subprocess
import sys
import time
from pathlib import Path

STEPS = [{"tool": "file.write", "args": {"path": f"new{i}.txt", "content": "right"}} for i in range(5)] + [{"say": "done"}]
CONFIG = """
allow = ["file.*"]
[policy]
use = "policy.grants"
[store]
use = "store.sqlite"
config = { path = ".harewire/runs.db" }
[snapshot]
use = "snapshot.local"
config = { path = ".harewire/files.db" }
[[tool]]
use = "file.write"
[[tool]]
use = "shell"
"""


def toml(steps: list) -> str:
    one = lambda s: "{ " + ", ".join(f"{k} = {one(v) if isinstance(v, dict) else json.dumps(v)}" for k, v in s.items()) + " }"
    return f'[loop]\nuse = "loop.scripted"\nconfig = {{ steps = [{", ".join(one(s) for s in steps)}] }}\n'


def main() -> None:
    exe = Path(sys.argv[1]).resolve()
    count, at_once = (int(a) for a in (sys.argv[2:] + ["5000", "10"][len(sys.argv) - 2 :])[:2])
    root = Path(__file__).resolve().parents[2] / "target" / "parallel-tries"
    shutil.rmtree(root, ignore_errors=True)
    project = root / "p"
    (project / "profiles").mkdir(parents=True)
    dice = random.Random(3)
    for i in range(count):
        at = project / f"part{i % 50}"
        at.mkdir(exist_ok=True)
        (at / f"file{i}.txt").write_bytes(dice.randbytes(dice.choice([200, 2000, 8000])))
    (project / "harewire.toml").write_text(CONFIG + toml(STEPS))
    (project / "profiles/other.toml").write_text('why = "the same, with another last word"\n' + toml(STEPS[:-1] + [{"say": "finished"}]))
    began = time.perf_counter()
    ran = subprocess.run(
        [exe, "compare", "write the files", "--profiles", "other", "--tries", str(at_once), "--at-once", str(at_once), "--check", "findstr right new4.txt", "--trust", "--json"],
        cwd=project,
        env={**os.environ, "HAREWIRE_HOME": str(root / "h")},
        capture_output=True,
        text=True,
        encoding="utf-8",
    )
    took = time.perf_counter() - began
    if not ran.stdout.strip():
        sys.exit(ran.stderr)
    comparison = json.loads(ran.stdout)
    print(f"{count:,} files, {2 * at_once} tries, {at_once} at once: {took:.0f} s in all")
    for profile in comparison["profiles"]:
        print(f"  {profile['profile']:<6} {profile['passed']} of {profile['counted']} passed, {profile['seconds']:.0f} s a try, cut off {profile['cut_off']}, not counted {profile['not_counted']}")
        for why in profile["why"]:
            print(f"      {why}")
    shutil.rmtree(root)


main()
