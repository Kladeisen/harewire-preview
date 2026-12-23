"""Any task by its id, also the generated ones that are in no list: `claims-11`, `claims-new-21`, `close-12`, `release-13`."""

from __future__ import annotations

import re

import hard
import release
from tasklib import Task
from selftest import load


def by_id(name: str) -> Task:
    if m := re.fullmatch(r"(claims|close|release)(-new)?-(\d+)", name):
        kind, new, seed = m[1], bool(m[2]), int(m[3])
        if kind == "claims":
            return hard.make_claims(seed, changed=new)
        if not new:
            return hard.make_close(seed) if kind == "close" else release.make_release(seed)
    for task in load("practice") + load("hard"):
        if task.id == name:
            return task
    raise SystemExit(f"there is no task `{name}`")
