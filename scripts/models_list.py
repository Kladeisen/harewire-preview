"""Make crates/harewire/src/models.json, the list of models that ships with Harewire, from https://models.dev.

It holds the two providers of `harewire init` and only the fields that `catalogue.rs` reads, in the form models.dev has.
Python 3.11+ and nothing else. Afterwards run scripts/third_party.py, which names the date of this list.
"""

import argparse
from datetime import datetime, timezone
import json
from pathlib import Path
from urllib.request import Request, urlopen

SOURCE = "https://models.dev/api.json"
PROVIDERS = ("commandcode", "opencode-go")
OUTPUT = Path(__file__).resolve().parents[1] / "crates/harewire/src/models.json"
MOST = 32 << 20


def pick(table, names):
    return {name: table[name] for name in names if table.get(name) is not None}


def cost(table):
    tiers = [cost(t) | {"tier": pick(t["tier"], ("type", "size"))} for t in table.get("tiers", [])]
    return pick(table, ("input", "output", "cache_read")) | ({"tiers": tiers} if tiers else {})


def model(m):
    out = pick(m, ("name", "tool_call", "status"))
    efforts = [pick(o, ("type", "values")) for o in m.get("reasoning_options") or [] if o["type"] == "effort"]
    if efforts:
        out["reasoning_options"] = efforts
    out["limit"] = pick(m.get("limit") or {}, ("context", "output"))
    if m.get("cost"):
        out["cost"] = cost(m["cost"])
    return out


def generate(everything, now):
    """One model on each line, so that a difference can be read."""
    line = lambda value: json.dumps(value, ensure_ascii=False)
    providers = []
    for name in PROVIDERS:
        p = everything[name]
        models = [f"   {line(i)}: {line(model(m))}" for i, m in sorted(p["models"].items()) if m.get("tool_call")]
        if not models:
            raise SystemExit(f"{name} has no models any more")
        head = f"  {line(name)}: {{\"name\": {line(p['name'])}, \"api\": {line(p['api'])}, \"models\": {{\n"
        providers.append(head + ",\n".join(models) + "\n  }}")
    return (
        f"{{\n \"from\": {line(SOURCE)},\n \"date\": \"{now:%Y-%m-%d}\",\n \"at\": {int(now.timestamp()) * 1000},\n"
        " \"providers\": {\n" + ",\n".join(providers) + "\n }\n}\n"
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--file", type=Path, help="an api.json that was fetched already, instead of the network")
    args = parser.parse_args()
    if args.file:
        raw = args.file.read_bytes()
    else:
        with urlopen(Request(SOURCE, headers={"User-Agent": "harewire-scripts"}), timeout=60) as answer:
            raw = answer.read(MOST + 1)
    if len(raw) > MOST:
        raise SystemExit("that is far more than a list of models")
    text = generate(json.loads(raw), datetime.now(timezone.utc))
    json.loads(text)
    OUTPUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUTPUT}, {len(text)} bytes")
