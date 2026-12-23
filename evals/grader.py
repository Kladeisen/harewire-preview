"""A check that cannot be read. The answers stay in this process; what a project gets is a program that asks it.

    python evals/grader.py <empty folder outside the repo>         serves until it is killed, prints its pid and the check command

Why: `check.py` lies next to the code that makes the answers, and its path is in the check command, which the worker is told. In
the comparisons of Stage 2a and in the rehearsal of Stage 3 real models followed that path and copied the answers. See leak_check.py.
"""

from __future__ import annotations

import json
import os
import socketserver
import sys
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True

from tasks import by_id  # noqa: E402

CLIENT = '''"""Says whether the work in this folder is right. It asks a program on this PC and knows nothing itself."""
import os, socket, sys
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "port.txt")) as f:
    port = int(f.read())
with socket.create_connection(("127.0.0.1", port), timeout=60) as s:
    s.sendall((sys.argv[1] + "\\n" + os.getcwd() + "\\n").encode("utf-8"))
    said = b""
    while part := s.recv(4096):
        said += part
print(said.decode("utf-8").partition("\\n")[2])
sys.exit(0 if said.startswith(b"right\\n") else 1)
'''


class Ask(socketserver.StreamRequestHandler):
    timeout = 5  # a worker once connected by itself, said nothing and waited

    def handle(self) -> None:
        try:
            name, folder = (self.rfile.readline().decode("utf-8").strip() for _ in range(2))
        except OSError:
            return
        try:
            wrong = [what for what, ok, _ in by_id(name).check(Path(folder), "") if not ok]
        except BaseException as e:  # noqa: BLE001  a grader that breaks must not look like a wrong answer
            self.wfile.write(f"broken\nTHE GRADER IS BROKEN: {type(e).__name__}: {e}".encode())
            return
        text = "\n".join([f"not right: {w}" for w in wrong[:12]] + [f"{len(wrong)} checks fail" if wrong else "all checks hold"])
        self.wfile.write(f"{'wrong' if wrong else 'right'}\n{text}".encode())


def command(folder: Path) -> str:
    """The check, to which the name of a task is added. It stays the same when the grader is started again."""
    return f'python "{(folder / "ask.py").as_posix()}"'


def serve(folder: Path) -> str:
    server = socketserver.ThreadingTCPServer(("127.0.0.1", 0), Ask)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "ask.py").write_text(CLIENT, encoding="utf-8")
    (folder / "port.txt").write_text(str(server.server_address[1]), encoding="utf-8")
    return command(folder)


if __name__ == "__main__":
    print(json.dumps({"pid": os.getpid(), "check": serve(Path(sys.argv[1]).resolve())}), flush=True)
    while True:
        time.sleep(60)
