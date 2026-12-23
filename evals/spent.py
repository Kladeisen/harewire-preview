"""What the model calls below some folders cost, by their logs. A run that is in two logs counts once.

    python evals/spent.py <folder> [<folder> …]
"""

from __future__ import annotations

import json
import sqlite3
import sys
from pathlib import Path


def spent(folder: Path) -> tuple[int, float]:
    seen: dict[tuple[str, str], float] = {}
    for db in (f for name in ("runs.db", "log.db", "store.db") for f in folder.rglob(name)):
        con = sqlite3.connect(f"file:{db.as_posix()}?mode=ro", uri=True)
        for run, data in con.execute("SELECT run, data FROM events WHERE kind = 'said'"):
            seen[run, data] = (json.loads(data).get("used") or {}).get("usd") or 0.0
        con.close()
    return len(seen), sum(seen.values())


if __name__ == "__main__":
    total = 0.0
    for name in sys.argv[1:]:
        calls, usd = spent(Path(name))
        total += usd
        print(f"{name}: {calls} calls, ${usd:.4f}")
    print(f"all: ${total:.4f}")
