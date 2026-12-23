"""Grade one practice task in the current folder, for `harewire --check` and `harewire compare`.

    python evals/check.py <task id>

Exit code 0 only if every check holds. Says which checks fail, but not what the right answer is: a model that is told
would only have to copy it.
"""

from __future__ import annotations

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
sys.dont_write_bytecode = True

from tasks import by_id  # noqa: E402

task = by_id(sys.argv[1])
wrong = [name for name, ok, _ in task.check(Path.cwd(), "") if not ok]
for name in wrong[:12]:
    print("not right:", name)
print(f"{len(wrong)} checks fail" if wrong else "all checks hold")
sys.exit(1 if wrong else 0)
