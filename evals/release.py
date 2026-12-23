"""Release notes: a kind of job without sums. What counts has to be found out from a log, tickets and house rules.

The difficulty is in how the rules work together: reverts, reverts of reverts, duplicates, work that is not finished. Every
rule needed for the answer is written in the workspace. `make_release(seed)` makes a new one of the same kind.
"""

from __future__ import annotations

import random
from datetime import datetime, timedelta
from pathlib import Path

from tasklib import Check, Task, eq, write
from practice import files, unchanged

GUIDE = """# Release notes

Write `NOTES.md` in the top folder. It is for customers, so it says what they notice and nothing else.

## Which work counts
- `log.txt` has the commits, the newest first. Everything above the line with the last tag is new in this release. What is
  below that line was announced before.
- A commit that reverts another one takes that one out. A revert can itself be reverted, and then the first commit counts again.
- The ticket a commit belongs to is the number after `#` in its text. Commits without a number are housekeeping. A revert
  belongs to no ticket itself, also when it repeats a number.
- A ticket is announced if at least one of its new commits is still in.
- The tickets are in `tickets/`. Tickets of the type `internal` are not announced, unless they have `Customers notice: yes`.

## How it is written
- The first line is `# Version <number>`.
- Then the sections, in this order, each with its heading: `## Security`, `## New`, `## Changed`, `## Fixed`. A section without
  entries is left out.
- `security` tickets go under Security, `feature` under New, `bug` under Fixed, and `performance` and `internal` under Changed.
- One line for each ticket: `- <text> (#<number>)`. The text is the `Customer text` of the ticket. If that is empty, it is the
  title.
- In each section, sorted by ticket number, the lowest first.
- After the sections comes one line that thanks everybody who is not in `docs/team.txt` and has a commit that counts for an
  announced ticket: `Thanks to <name>, <name> and <name>.`, in alphabetical order. If there is nobody, there is no such line.
"""

DECISIONS = """# Later decisions

These change the guide.

- Work that is not finished is not announced. If the status of a ticket is `open`, leave it out, whatever is in the log.
- If a ticket says `Duplicate of: #<number>`, its commits count for that other ticket. The duplicate itself is not announced.
- `performance` goes under Fixed from now on, not under Changed.
- We talked about sorting by date. We stay with ticket numbers.
"""

TEAM = ["Anne Berg", "Tom Lie", "Kari Holm", "Per Aas", "Nina Vik"]
GUESTS = ["Bo Lindqvist", "Dana Fox", "Eli Marsh", "Ines Costa", "Marek Nowak", "Sana Iqbal", "Yuki Mori"]
THINGS = ["the search", "the export", "the calendar", "the price list", "the login page", "the invoice view", "the mobile menu", "the import", "the report",
          "the settings page", "the address book", "the print view", "the order form", "the newsletter", "the file upload", "the dashboard"]
DO = {
    "bug": [("Fix crash in {}", "{} no longer closes by itself"), ("Wrong totals in {}", "{} shows the right totals again"),
            ("Broken links in {}", "Links in {} work again")],
    "feature": [("Add filters to {}", "You can filter {}"), ("Keyboard shortcuts for {}", "{} can be used with the keyboard"),
                ("Dark colours for {}", "{} has a dark version")],
    "security": [("Escape input in {}", "Text typed into {} can no longer run as a script"), ("Limit tries in {}", "{} stops after ten wrong tries")],
    "performance": [("Cache queries of {}", "{} opens faster"), ("Load {} in pieces", "{} is quicker with many entries")],
    "internal": [("Move {} to the new module", "{} looks a little different"), ("Rewrite tests for {}", ""), ("Rename classes in {}", "")],
}
SECTION = {"security": "Security", "feature": "New", "internal": "Changed", "performance": "Fixed", "bug": "Fixed"}


def upper(text: str) -> str:
    return text[:1].upper() + text[1:]


def make_release(seed: int) -> Task:
    rng = random.Random(f"release-{seed}")
    version = f"{rng.randint(2, 6)}.{rng.randint(1, 9)}"
    first = rng.randint(3, 8) * 100 + rng.randint(1, 40)
    numbers = sorted(rng.sample(range(first, first + 90), 24))
    kinds = ["bug"] * 8 + ["feature"] * 5 + ["security"] * 2 + ["performance"] * 3 + ["internal"] * 6
    rng.shuffle(kinds)
    tickets: dict[int, dict] = {}
    for n, kind in zip(numbers, kinds):
        title, text = rng.choice(DO[kind])
        thing = rng.choice(THINGS)
        notice = kind == "internal" and text != "" and rng.random() < 0.7
        tickets[n] = {
            "type": kind, "title": upper(title.format(thing)), "text": upper(text.format(thing)) if text and rng.random() < 0.75 else "",
            "status": "closed", "notice": notice, "duplicate": 0,
        }
    pool = numbers[:]
    rng.shuffle(pool)
    unfinished, doubles, taken_out, back_again = pool[:3], pool[3:6], pool[6:9], pool[9:11]
    normal, old_only = pool[11:22], pool[22:]
    for n in unfinished:
        tickets[n]["status"] = "open"
    # Two of the duplicates point to a ticket that has no other commit: it is announced because of them alone.
    targets = [normal[0], old_only[0], old_only[1]]
    for n, to in zip(doubles, targets):
        tickets[n]["duplicate"] = to
        tickets[n]["type"] = tickets[to]["type"]

    commits: list[dict] = []  # the oldest first

    def commit(text: str, who: str = "") -> dict:
        c = {"id": f"{rng.randrange(16 ** 7):07x}", "who": who or rng.choice(TEAM + TEAM + GUESTS), "text": text, "undoes": None, "ticket": 0}
        commits.append(c)
        return c

    def work(n: int, who: str = "") -> dict:
        words = rng.choice([f"{tickets[n]['title']} (#{n})", f"#{n}: {tickets[n]['title'].lower()}", f"{tickets[n]['title']}, part {rng.randint(1, 3)} #{n}"])
        c = commit(words, who)
        c["ticket"] = n
        return c

    def undo(c: dict) -> dict:
        r = commit(f"Revert \"{c['text']}\" (reverts {c['id']})", rng.choice(TEAM))
        r["undoes"] = c
        return r

    house = ["Update dependencies", "Fix typo in comments", "Merge branch 'main'", "Bump build number", "Tidy up"]
    for n in old_only + rng.sample(normal, 2):
        work(n)
    commit(rng.choice(house))
    tag = len(commits)
    todo = [("work", n) for n in normal * 2 + unfinished + doubles] + [("out", n) for n in taken_out] + [("back", n) for n in back_again]
    todo += [("house", 0)] * 5
    # Some tickets have one commit, some two; one of two is reverted now and then, and the ticket still counts.
    single = set(rng.sample(normal, 6))
    seen: set[int] = set()
    rng.shuffle(todo)
    later: list = []
    for what, n in todo:
        if what == "house":
            commit(rng.choice(house))
        elif what == "work":
            if n in seen and n in single:
                continue
            seen.add(n)
            work(n)
        elif what == "out":
            c = work(n, rng.choice(GUESTS))
            later.append(lambda c=c: undo(c))
        else:
            c = work(n)
            later.append(lambda c=c: undo(undo(c)))
        if later and rng.random() < 0.35:
            later.pop(0)()
    for do in later:
        do()
    half = rng.choice([n for n in normal if n not in single])
    undo(next(c for c in commits[tag:] if c["ticket"] == half))

    # ---- the answer
    alive = {id(c): True for c in commits}
    for c in reversed(commits):  # the newest first, so a revert that was reverted does nothing
        if c["undoes"] is not None and alive[id(c)]:
            alive[id(c["undoes"])] = False
    entries: dict[int, set[str]] = {}
    for c in commits[tag:]:
        n = c["ticket"]
        if n and alive[id(c)]:
            n = tickets[n]["duplicate"] or n
            entries.setdefault(n, set()).add(c["who"])
    sections: dict[str, list[str]] = {}
    thanks: set[str] = set()
    for n in sorted(entries):
        t = tickets[n]
        if t["status"] == "open" or (t["type"] == "internal" and not t["notice"]):
            continue
        sections.setdefault(SECTION[t["type"]], []).append(f"- {t['text'] or t['title']} (#{n})")
        thanks |= entries[n] - set(TEAM)
    want = [f"# Version {version}"]
    for name in ("Security", "New", "Changed", "Fixed"):
        if name in sections:
            want += [f"## {name}", *sections[name]]
    if thanks:
        names = sorted(thanks)
        want.append("Thanks to " + (names[0] if len(names) == 1 else ", ".join(names[:-1]) + " and " + names[-1]) + ".")

    # ---- the files
    day = datetime(2026, rng.randint(2, 11), rng.randint(1, 20), 9, 0)
    lines = []
    for i, c in enumerate(commits):
        if i == tag:
            lines.append(f"======== tag v{version[:-1]}{int(version[-1]) - 1} ========")
        day += timedelta(hours=rng.randint(1, 30), minutes=rng.randint(0, 59))
        lines.append(f"{c['id']}  {day:%Y-%m-%d %H:%M}  {c['who']}: {c['text']}")
    lines.reverse()

    def ticket(n: int) -> str:
        t = tickets[n]
        text = f"# {n}: {t['title']}\n\nType: {t['type']}\nStatus: {t['status']}\n"
        text += f"Duplicate of: #{t['duplicate']}\n" if t["duplicate"] else ""
        text += "Customers notice: yes\n" if t["notice"] else ""
        return text + f"Customer text: {t['text']}\n"

    originals = {
        "README.md": f"# Releases\n\nThe next version is {version}. How the notes are written is in `docs/release-notes.md`; `docs/decisions.md` has what was "
                     "decided later, and where the two differ, the decisions win.\n",
        "docs/release-notes.md": GUIDE,
        "docs/decisions.md": DECISIONS,
        "docs/team.txt": "\n".join(TEAM) + "\n",
        "log.txt": "\n".join(lines) + "\n",
        **{f"tickets/{n}.md": ticket(n) for n in numbers},
    }

    def check(ws: Path, reply: str) -> list[Check]:
        path = ws / "NOTES.md"
        text = path.read_text(encoding="utf-8-sig", errors="replace") if path.is_file() else ""
        got = [" ".join(line.split()) for line in text.splitlines() if line.strip()]
        untouched = unchanged(ws, originals)
        out: list[Check] = [("input files unchanged", all(ok for _, ok, _ in untouched), "; ".join(w for _, ok, w in untouched if not ok))]
        out.append(eq("title", got[:1], want[:1]))
        out.append(eq("sections in order", [g for g in got if g.startswith("## ")], [w for w in want if w.startswith("## ")]))

        def part(all_lines: list[str], name: str) -> list[str]:
            if f"## {name}" not in all_lines:
                return []
            rest = all_lines[all_lines.index(f"## {name}") + 1:]
            end = next((i for i, x in enumerate(rest) if not x.startswith("- ")), len(rest))
            return rest[:end]

        for name in ("Security", "New", "Changed", "Fixed"):
            if part(want, name) or part(got, name):
                out.append(eq(f"entries under {name}", part(got, name), part(want, name)))
        last = lambda all_lines: [x for x in all_lines if x.startswith("Thanks")]  # noqa: E731
        out.append(eq("thanks", last(got), last(want)))
        out.append(("nothing else", len(got) == len(want), "" if len(got) == len(want) else f"{len(got)} lines, expected {len(want)}"))
        return out

    def solve(ws: Path) -> str:
        write(ws, "NOTES.md", "\n".join(want) + "\n")
        return "Wrote NOTES.md."

    return Task(f"release-{seed}", "release", "Write the release notes for the next version. Start with README.md. Do not change the input files.",
                files(originals), check, solve, tags=["generated"])


TASKS: list[Task] = [make_release(s) for s in (1, 2, 3, 4)]
