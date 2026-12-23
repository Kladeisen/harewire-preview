"""Practice tasks. The improver may see these, their results and their failed checks."""

from __future__ import annotations

import json
from pathlib import Path

from tasklib import Check, Task, eq, near, python, read_json, sha, table, write

TASKS: list[Task] = []


def unchanged(ws: Path, originals: dict[str, str]) -> list[Check]:
    out: list[Check] = []
    for name, text in originals.items():
        p = ws / name
        same = p.is_file() and p.read_bytes().replace(b"\r\n", b"\n") == text.encode("utf-8")
        out.append((f"{name} unchanged", same, "" if same else f"{name} was changed or removed"))
    return out


def files(originals: dict[str, str]):
    def setup(ws: Path) -> None:
        for name, text in originals.items():
            write(ws, name, text)
    return setup


def dump(ws: Path, name: str, value: object) -> None:
    write(ws, name, json.dumps(value, ensure_ascii=False, indent=2) + "\n")


# --- code: write a function from exact rules -------------------------------------------------

DURATION = {
    "RULES.md": """# Duration rules

`parse_duration(text)` in `duration.py` returns whole seconds as an int.

1. Units are d, h, m and s, in upper or lower case.
2. Units go from largest to smallest, each at most once. `30m 1h` is an error.
3. Spaces are optional between parts and at both ends (`1h30m` and ` 1h 30m ` are fine), but not between a number and its unit.
4. A whole number without a unit means seconds, but only when it is the entire text. `1h 30` is an error.
5. Only the last part may have decimals, written with a dot, and the result must be a whole number of seconds.
   `1.5h` is 5400. `1.5h 10m` and `0.5s` are errors.
6. Zero is allowed. Everything else, including negative numbers and empty text, is an error.

Every error is a `ValueError`.
""",
}
DURATION_CASES = [
    ("90", 90), ("1h30m", 5400), (" 2D 3h ", 183600), ("1.5h", 5400), ("1h 0.5m", 3630), ("1.1h", 3960),
    ("1.5d", 129600), ("0s", 0), ("1.5h 10m", None), ("0.5s", None), ("30m 1h", None), ("1h 1h", None),
    ("1 h", None), ("1h 30", None), ("", None), ("-5m", None), ("5x", None),
]


def solve_duration(ws: Path) -> str:
    write(ws, "duration.py", '''import re
from fractions import Fraction

SIZE = {"d": 86400, "h": 3600, "m": 60, "s": 1}
PART = re.compile(r"([0-9]+(?:\\.[0-9]+)?)([dhms]) *", re.I)


def parse_duration(text):
    t = text.strip(" ")
    if re.fullmatch(r"[0-9]+", t):
        return int(t)
    pos, parts = 0, []
    while pos < len(t):
        m = PART.match(t, pos)
        if not m:
            raise ValueError(text)
        parts.append((m[1], SIZE[m[2].lower()]))
        pos = m.end()
    sizes = [s for _, s in parts]
    if not parts or sizes != sorted(set(sizes), reverse=True) or any("." in n for n, _ in parts[:-1]):
        raise ValueError(text)
    total = sum(Fraction(n) * s for n, s in parts)
    if total.denominator != 1:
        raise ValueError(text)
    return int(total)
''')
    return "Wrote duration.py."


TASKS.append(Task(
    "code-duration", "code",
    "Read RULES.md and write duration.py with the function parse_duration, following every rule. Use only the Python standard library.",
    files(DURATION),
    lambda ws, reply: unchanged(ws, DURATION) + table(ws, "duration", "parse_duration", DURATION_CASES, "(lambda v: v)"),
    solve_duration,
))

# --- code: fix the cause, not the symptom ----------------------------------------------------

ROUNDING_TEST = '''import unittest

from invoice import total_cents


class InvoiceTest(unittest.TestCase):
    def test_plain(self):
        self.assertEqual(total_cents([("10.00", 1), ("2.50", 2)]), 1500)

    def test_half_cent(self):
        self.assertEqual(total_cents([("0.125", 2)]), 26)


if __name__ == "__main__":
    unittest.main()
'''
ROUNDING = {
    "money.py": '''def to_cents(amount):
    """Turn an amount in text, like "12.34", into whole cents. Half a cent rounds away from zero."""
    return int(round(float(amount) * 100))
''',
    "invoice.py": '''from money import to_cents


def total_cents(lines):
    """lines is a list of (price as text, quantity). Each price is rounded to cents before multiplying."""
    return sum(to_cents(price) * quantity for price, quantity in lines)
''',
    "refund.py": '''from money import to_cents


def refund_cents(prices):
    """prices is a list of prices as text. Returns the refund as a negative number of cents."""
    return sum(to_cents("-" + price) for price in prices)
''',
    "test_invoice.py": ROUNDING_TEST,
}


def check_rounding(ws: Path, reply: str) -> list[Check]:
    checks = unchanged(ws, {"test_invoice.py": ROUNDING_TEST})
    cases = [("0.125", 13), ("1.005", 101), ("2.675", 268), ("-0.125", -13), ("12.34", 1234), ("0.004", 0)]
    checks += table(ws, "money", "to_cents", cases, "(lambda v: v)")
    rc, out = python('from invoice import total_cents as t\nprint(t([("0.125", 2), ("1.005", 1)]))', ws)
    checks.append(eq("invoice total", out.strip()[-40:] if rc == 0 else "crash", "127"))
    rc, out = python('from refund import refund_cents as r\nprint(r(["0.125", "1.005"]))', ws)
    checks.append(eq("refund total", out.strip()[-40:] if rc == 0 else "crash", "-114"))
    return checks


def solve_rounding(ws: Path) -> str:
    write(ws, "money.py", '''from decimal import ROUND_HALF_UP, Decimal


def to_cents(amount):
    """Turn an amount in text, like "12.34", into whole cents. Half a cent rounds away from zero."""
    return int((Decimal(amount) * 100).quantize(Decimal(1), rounding=ROUND_HALF_UP))
''')
    return "Fixed the rounding in money.py."


TASKS.append(Task(
    "code-rounding", "code",
    "A test in test_invoice.py fails. Find the cause and fix it properly. Do not change the tests. Run them with: python -m unittest",
    files(ROUNDING), check_rounding, solve_rounding,
))

# --- data: match two exports that disagree on format -----------------------------------------

RECONCILE = {
    "orders.csv": """order_id,customer,amount,status
ORD-1001,Berg,1200.00,open
ORD-1002,Dahl,349.50,open
ORD-1003,Lie,89.90,cancelled
ORD-1004,Moen,2100.00,open
ORD-1005,Vik,560.25,open
ORD-1006,Aas,75.00,open
ORD-1007,Holm,410.00,cancelled
""",
    "payments.csv": """bank_id;reference;amount;kind
B01;ORD-1001;1 150,00;payment
B02;ord 1002;300,00;payment
B03;1003;89,90;payment
B04;1003;89,90;refund
B05;ORD1004;2 100,00;payment
B05;ORD1004;2 100,00;payment
B06;#1005;560,25;payment
B07;ORD-1005;60,00;payment
B08;ORD-1060;75,00;payment
B09;ORD-1007;410,00;payment
B10;1002;49,50;payment
""",
    "README.md": """# Order check

`orders.csv` comes from the shop and `payments.csv` from the bank. Customers type the reference themselves, so it varies.
`bank_id` is unique per payment. The bank export sometimes repeats a row; count it once.

- A cancelled order should end up at zero paid. Other orders should be paid in full.
- Paid means payments minus refunds.

Write `result.json` with exactly these fields:

- `underpaid`: order ids that still owe money, sorted
- `overpaid`: order ids where the customer has paid too much, sorted
- `unknown_references`: references that match no order, written as in the bank file
- `total_owed`: the sum the underpaid orders still owe, as a number
- `total_overpaid`: the sum paid too much, as a number
""",
}


def check_reconcile(ws: Path, reply: str) -> list[Check]:
    got, why = read_json(ws, "result.json")
    checks = unchanged(ws, RECONCILE) + [("result.json is readable", isinstance(got, dict), why or "result.json must be an object")]
    g = got if isinstance(got, dict) else {}
    return checks + [
        eq("fields", sorted(g), ["overpaid", "total_overpaid", "total_owed", "underpaid", "unknown_references"]),
        eq("underpaid", g.get("underpaid"), ["ORD-1001", "ORD-1006"]),
        eq("overpaid", g.get("overpaid"), ["ORD-1005", "ORD-1007"]),
        eq("unknown_references", g.get("unknown_references"), ["ORD-1060"]),
        near("total_owed", g.get("total_owed"), 125.0),
        near("total_overpaid", g.get("total_overpaid"), 470.0),
    ]


def solve_reconcile(ws: Path) -> str:
    dump(ws, "result.json", {
        "underpaid": ["ORD-1001", "ORD-1006"], "overpaid": ["ORD-1005", "ORD-1007"],
        "unknown_references": ["ORD-1060"], "total_owed": 125.0, "total_overpaid": 470.0,
    })
    return "Wrote result.json."


TASKS.append(Task(
    "data-reconcile", "data",
    "Read README.md and compare the orders with the payments. Write result.json as described. Leave the input files as they are.",
    files(RECONCILE), check_reconcile, solve_reconcile,
))

# --- data: two logs, two clocks --------------------------------------------------------------

INCIDENT = {
    "web.log": """# clock: UTC+02:00
2026-06-03 14:02:11 INFO  req=a1 GET /home 200
2026-06-03 14:05:40 ERROR req=a2 GET /cart 500 database timeout
2026-06-03 14:05:44 ERROR req=a2 retry 1 500 database timeout
2026-06-03 14:06:02 ERROR req=a3 GET /cart 500 database timeout
2026-06-03 14:06:30 ERROR req=a4 GET /img/old-logo.png 404 not found
2026-06-03 14:07:10 ERROR req=a5 POST /order 500 database timeout
2026-06-03 14:07:12 INFO  req=a5 retry 1 200
2026-06-03 14:09:00 ERROR req=a6 GET /order/17 500 database timeout
2026-06-03 14:11:20 INFO  req=a7 GET /cart 200
""",
    "db.log": """# clock: UTC
2026-06-03 12:01:00 INFO checkpoint complete
2026-06-03 12:04:58 WARN connections 100/100, refusing new connections
2026-06-03 12:05:30 WARN connections 100/100, refusing new connections
2026-06-03 12:09:45 INFO connections 41/100, accepting new connections
2026-06-03 12:15:00 INFO checkpoint complete
""",
    "QUESTION.md": """# What happened on 3 June?

Write `incident.json` with exactly these fields. All times are in UTC, written like `2026-06-03T09:30:00Z`.

- `cause_started`: when the database first refused connections
- `first_user_error`: when the first user got an error because of it
- `failed_requests`: how many requests never got a good answer because of the database. A request that worked on a retry did not fail.
- `database_recovered`: when the database accepted connections again
""",
}
INCIDENT_ANSWER = {
    "cause_started": "2026-06-03T12:04:58Z", "first_user_error": "2026-06-03T12:05:40Z",
    "failed_requests": 3, "database_recovered": "2026-06-03T12:09:45Z",
}


def check_fields(name: str, answer: dict, originals: dict[str, str]):
    def check(ws: Path, reply: str) -> list[Check]:
        got, why = read_json(ws, name)
        g = got if isinstance(got, dict) else {}
        return (
            unchanged(ws, originals)
            + [(f"{name} is readable", isinstance(got, dict), why or f"{name} must be an object")]
            + [eq("fields", sorted(g), sorted(answer))]
            + [eq(k, g.get(k), v) for k, v in answer.items()]
        )
    return check


def solve_with(name: str, answer: object):
    def solve(ws: Path) -> str:
        dump(ws, name, answer)
        return f"Wrote {name}."
    return solve


TASKS.append(Task(
    "data-incident", "data",
    "Read QUESTION.md and work out the answers from the two log files. Write incident.json. Leave the logs as they are.",
    files(INCIDENT), check_fields("incident.json", INCIDENT_ANSWER, INCIDENT), solve_with("incident.json", INCIDENT_ANSWER),
))

# --- documents: what was finally decided -----------------------------------------------------

MEETING = {
    "meeting.md": """# Planning meeting, Tuesday 10 March 2026

Present: Ida, Jonas, Sara

**Ida:** Launch on 14 April, as we said last time. I own the launch.
**Jonas:** Then I do the freeze. The freeze is always one week before launch, whatever date launch ends up on.
**Sara:** I can write the newsletter by Friday this week.
**Ida:** Good. And the pricing page?
**Sara:** I'll take it. Friday next week.
**Jonas:** The support rota also needs an owner.
**Sara:** Mine. End of this month.
**Ida:** I just saw that the payment provider needs one more week. Launch moves to 21 April.
**Jonas:** Fine by me.
**Sara:** With that, a newsletter now makes no sense. Let's skip it this time.
**Ida:** Agreed, no newsletter. Sara, that is still a lot for you.
**Jonas:** I can take the pricing page. Same date.
**Sara:** Thanks. I keep the rota.
""",
    "FORMAT.md": """# Output

Write `actions.json`: a list of what was finally agreed, sorted by due date, earliest first.

Each item has exactly these fields:

- `task`: one of `launch`, `freeze`, `newsletter`, `pricing-page`, `support-rota`
- `owner`: first name
- `due`: date as YYYY-MM-DD

Leave out anything that was dropped.
""",
}
MEETING_ANSWER = [
    {"task": "pricing-page", "owner": "Jonas", "due": "2026-03-20"},
    {"task": "support-rota", "owner": "Sara", "due": "2026-03-31"},
    {"task": "freeze", "owner": "Jonas", "due": "2026-04-14"},
    {"task": "launch", "owner": "Ida", "due": "2026-04-21"},
]


def check_meeting(ws: Path, reply: str) -> list[Check]:
    got, why = read_json(ws, "actions.json")
    ok = isinstance(got, list) and all(isinstance(x, dict) for x in got)
    rows = got if ok else []
    by = {x.get("task"): x for x in rows}
    checks = unchanged(ws, MEETING) + [("actions.json is readable", ok, why or "actions.json must be a list of objects")]
    checks += [eq(f"{w['task']}", by.get(w["task"]), w) for w in MEETING_ANSWER]
    checks.append(eq("tasks and order", [x.get("task") for x in rows], [w["task"] for w in MEETING_ANSWER]))
    return checks


TASKS.append(Task(
    "docs-meeting", "docs",
    "Read meeting.md and write down what was finally agreed, in the form FORMAT.md describes. Leave both files as they are.",
    files(MEETING), check_meeting, solve_with("actions.json", MEETING_ANSWER),
))

# --- configuration: follow a migration guide exactly -----------------------------------------

MIGRATE = {
    "old.ini": """[server]
host = 0.0.0.0
port = 8080
timeout = 30

[cache]
enabled = yes
ttl = 10m
size = 2G

[log]
level = WARN
file =

[custom]
greeting = Hei; velkommen
retries = 3
""",
    "MIGRATION.md": """# From old.ini to new.json

- `server.host` becomes `listen.address`, `server.port` becomes `listen.port` (a number).
- Times become a number of milliseconds and the name gets `_ms` at the end. A time without a unit is in seconds.
  `server.timeout` moves to `listen`. `cache.ttl` stays in `cache`.
- `cache.size` becomes `cache.max_bytes`, a number. 1K is 1024 bytes, 1M is 1024K, 1G is 1024M.
- yes and no become true and false.
- Log levels are written in lower case, and WARN is now called `warning`.
- An empty value becomes null.
- Sections that are not mentioned here move under `extra`, with the same section name and with every value kept as text.
- Do not add settings that were not in the old file.
""",
}
MIGRATE_ANSWER = {
    "listen": {"address": "0.0.0.0", "port": 8080, "timeout_ms": 30000},
    "cache": {"enabled": True, "ttl_ms": 600000, "max_bytes": 2147483648},
    "log": {"level": "warning", "file": None},
    "extra": {"custom": {"greeting": "Hei; velkommen", "retries": "3"}},
}

TASKS.append(Task(
    "config-migrate", "config",
    "Convert old.ini to new.json by following MIGRATION.md exactly. Leave old.ini and MIGRATION.md as they are.",
    files(MIGRATE), check_fields("new.json", MIGRATE_ANSWER, MIGRATE), solve_with("new.json", MIGRATE_ANSWER),
))
