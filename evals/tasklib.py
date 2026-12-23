"""Shared pieces for the tasks of the evals. Standard library only.

A task is: a goal in plain words, files in a fresh workspace, and checks that a program can decide.
Checks never ask a model. Every task also carries a reference solution, so the suite can prove that the
task is solvable (score 1.0) and that doing nothing is not enough (score below 1.0).
"""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path
from typing import Callable, Sequence

Check = tuple[str, bool, str]


@dataclass
class Task:
    id: str
    family: str
    goal: str
    setup: Callable[[Path], None]
    check: Callable[[Path, str], list[Check]]
    solve: Callable[[Path], str]
    minutes: int = 8
    tags: list[str] = field(default_factory=list)


@dataclass
class Grade:
    passed: bool
    score: float
    failed: list[str]


def grade(task: Task, ws: Path, reply: str) -> Grade:
    """passed: every check holds. score: 0.0 is what an untouched workspace gets, 1.0 is everything right."""
    with tempfile.TemporaryDirectory() as tmp:
        task.setup(Path(tmp))
        idle_checks = task.check(Path(tmp), "")
    idle = sum(ok for _, ok, _ in idle_checks) / len(idle_checks)
    checks = task.check(ws, reply)
    raw = sum(ok for _, ok, _ in checks) / len(checks)
    score = 0.0 if idle >= 1.0 else max(0.0, (raw - idle) / (1.0 - idle))
    return Grade(all(ok for _, ok, _ in checks), round(score, 4), [why or name for name, ok, why in checks if not ok])


def write(ws: Path, name: str, text: str, newline: str = "\n") -> None:
    p = ws / name
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(text.replace("\r\n", "\n").replace("\n", newline).encode("utf-8"))


def sha(p: Path) -> str:
    return hashlib.sha256(p.read_bytes()).hexdigest() if p.is_file() else "missing"


def snapshot(ws: Path) -> dict[str, str]:
    skip = {"__pycache__", ".git", ".pytest_cache"}
    return {
        p.relative_to(ws).as_posix(): sha(p)
        for p in sorted(ws.rglob("*"))
        if p.is_file() and not skip & set(p.relative_to(ws).parts)
    }


def read_json(ws: Path, name: str) -> tuple[object, str]:
    """(value, "") or (None, why)."""
    p = ws / name
    if not p.is_file():
        return None, f"{name} is missing"
    try:
        return json.loads(p.read_text(encoding="utf-8-sig")), ""
    except (ValueError, UnicodeDecodeError) as e:
        return None, f"{name} is not valid JSON: {e}"


def eq(name: str, got: object, want: object) -> Check:
    return name, got == want, "" if got == want else f"{name}: got {short(got)}, expected {short(want)}"


def near(name: str, got: object, want: float, tol: float = 0.005) -> Check:
    ok = isinstance(got, (int, float)) and not isinstance(got, bool) and abs(got - want) <= tol
    return name, ok, "" if ok else f"{name}: got {short(got)}, expected {want}"


def short(v: object) -> str:
    s = repr(v)
    return s if len(s) < 160 else s[:157] + "..."


def python(code: str, ws: Path, *args: str, timeout: int = 30, stdin: str = "") -> tuple[int, str]:
    """Run a hidden script with the workspace importable, from an empty directory."""
    env = {k: v for k, v in os.environ.items() if "KEY" not in k and "TOKEN" not in k}
    env.update(PYTHONDONTWRITEBYTECODE="1", PYTHONUTF8="1", PYTHONPATH=str(ws))
    with tempfile.TemporaryDirectory() as tmp:
        f = Path(tmp) / "hidden.py"
        f.write_text(code, encoding="utf-8")
        try:
            r = subprocess.run(
                [sys.executable, str(f), *args], cwd=tmp, env=env, capture_output=True, text=True,
                encoding="utf-8", errors="replace", timeout=timeout, input=stdin,
            )
        except subprocess.TimeoutExpired:
            return 124, "timed out"
        return r.returncode, r.stdout + r.stderr


def table(ws: Path, module: str, func: str, cases: Sequence[tuple[str, object]], conv: str = "str") -> list[Check]:
    """Hidden table test: each case is (input, expected string) or (input, None) when ValueError is expected."""
    code = f"""
import json, sys
from {module} import {func} as f
out = []
for text, want in json.loads(sys.argv[1]):
    try:
        got = {conv}(f(text))
    except ValueError:
        got = None
    except Exception as e:
        got = "crash: " + type(e).__name__
    out.append(got)
print("@@" + json.dumps(out))
"""
    rc, out = python(code, ws, json.dumps(cases))
    line = next((x[2:] for x in out.splitlines() if x.startswith("@@")), None)
    if line is None:
        return [("hidden cases ran", False, f"hidden cases did not run: {out[-300:]}")]
    got = json.loads(line)
    checks: list[Check] = [("hidden cases ran", True, "")]
    for (text, want), g in zip(cases, got):
        ok = g == want
        checks.append((f"case {text!r}", ok, "" if ok else f"{func}({text!r}) gave {g!r}, the rules say {want!r}"))
    return checks
