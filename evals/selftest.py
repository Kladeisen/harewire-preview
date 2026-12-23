"""Prove that the tasks themselves are sound. No model is used.

    python evals/selftest.py [folder with more task files]

For every task: doing nothing must not pass and must score 0.0, the reference solution must score exactly 1.0, and
the checks must not change the workspace. Exit code 1 if any task is unsound.
"""

from __future__ import annotations

import importlib
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from tasklib import Task, grade, snapshot  # noqa: E402


def load(module: str, folder: Path = HERE) -> list[Task]:
    if str(folder) not in sys.path:
        sys.path.insert(0, str(folder))
    return importlib.import_module(module).TASKS


def main() -> int:
    tasks = load("practice") + load("hard") + load("release")
    if len(sys.argv) > 1:
        folder = Path(sys.argv[1]).resolve()
        for f in sorted(folder.glob("*.py")):
            tasks = tasks + load(f.stem, folder)
    bad = 0
    ids = [t.id for t in tasks]
    for t in tasks:
        problems = ["duplicate id"] if ids.count(t.id) > 1 else []
        with tempfile.TemporaryDirectory() as tmp:
            ws = Path(tmp)
            t.setup(ws)
            idle = grade(t, ws, "")
            if idle.passed or idle.score != 0.0:
                problems.append("doing nothing passes")
            reply = t.solve(ws)
            before = snapshot(ws)
            done = grade(t, ws, reply)
            if not done.passed or done.score != 1.0:
                problems.append("reference solution fails: " + "; ".join(done.failed))
            if snapshot(ws) != before:
                problems.append("the checks changed the workspace")
        print(f"{'BAD' if problems else 'ok ':3} {t.id:18} {t.family:8} idle {idle.score:.2f}  solved {done.score:.2f}  {'; '.join(problems)}")
        bad += bool(problems)
    print(f"{len(tasks) - bad} of {len(tasks)} tasks are sound")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
