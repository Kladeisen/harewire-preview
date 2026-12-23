"""Harder tasks, generated from a seed so new instances of the same kind can be made at will.

The difficulty is in the amount of work and in rules spread over several files, never in trick wording.
Every rule needed for the answer is written in the workspace.
"""

from __future__ import annotations

import ast
import json
import random
import re
from datetime import date, timedelta
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

from tasklib import Check, Task, eq, near, python, read_json, write
from practice import dump, files, unchanged

CENT = Decimal("0.01")


def money(v: Decimal) -> Decimal:
    return v.quantize(CENT, rounding=ROUND_HALF_UP)


# --- month close: several exports, a guide, and later notes that override it ------------------

GUIDE = """# Closing guide

We close one month at a time. Write `report.json` in the top folder.

## Sales
- `shop/orders.csv` holds the orders. `gross` includes VAT and is in the order's own currency.
- When an order is corrected, the shop adds a new row with the same order number further down. Only the last row for an
  order number counts, for everything: date, amount and status.
- An order counts if it is dated in the month and its status is `paid` or `sent`.
- Convert each order to NOK with `docs/rates.csv` and round to two decimals, half up, before adding.

## Refunds
- `shop/refunds.csv` holds refunds. They count in the month they are dated, also when the order is older.
- Convert and round each refund the same way.

## VAT
- VAT is 25 percent on top of the net price, so it is one fifth of the gross amount.
- Customers with a number starting with X are abroad and pay no VAT.
- Work it out per order in NOK, round to two decimals, half up, then add. Refunds do not change it.

## Bank
- `bank/transactions.csv` is in NOK. Amounts in brackets are money going out and can be ignored.
- The text holds the order number. An order can be paid in several parts; add them together.

## The report
Exactly these fields. Amounts are numbers in NOK with at most two decimals, lists are sorted.

- `orders_counted`: how many orders count
- `sales`: the sum of the orders that count
- `refunds`: the sum of the refunds that count, as a positive number
- `vat`: the VAT on the orders that count
- `not_paid`: numbers of orders that count but have no payment in the bank
- `wrong_amount`: numbers of orders that count and are paid, but not with exactly the right amount
- `unknown_payments`: order numbers in incoming bank payments that are not in `orders.csv` at all
"""


def make_close(seed: int) -> Task:
    rng = random.Random(f"close-{seed}")
    month = rng.choice([3, 4, 5, 9, 10])
    first = date(2026, month, 1)
    last = date(2026, month + 1, 1) - timedelta(days=1)
    book_day = date(2026, month, rng.randint(10, 18))
    rates = {"NOK": Decimal("1"), "EUR": Decimal(rng.randint(1120, 1180)) / 100, "USD": Decimal(rng.randint(1000, 1090)) / 100,
             "SEK": Decimal(rng.randint(980, 1040)) / 1000}
    good_usd = rates["USD"] + Decimal(rng.randint(11, 39)) / 100
    names = ["Berg", "Dahl", "Lie", "Moen", "Vik", "Aas", "Holm", "Lund", "Hauge", "Strand"]

    rows: list[dict] = []
    for i in range(110):
        day = first + timedelta(days=rng.randint(-4, (last - first).days + 4))
        rows.append({
            "no": f"S{seed % 10}{1000 + i * 3}", "day": day, "cust": f"{rng.choice('NNNX')}{rng.randint(100, 999)}",
            "name": rng.choice(names), "cat": rng.choice(["tools", "books", "clothes"]), "cur": rng.choice(["NOK", "NOK", "EUR", "USD", "SEK"]),
            "gross": Decimal(rng.randint(1500, 480000)) / 100, "status": rng.choice(["paid", "paid", "sent", "sent", "sent", "cancelled", "test"]),
        })
    fixes = []
    for r in rng.sample(rows, 12):
        f = dict(r)
        kind = rng.choice(["gross", "status", "day"])
        if kind == "gross":
            f["gross"] = Decimal(rng.randint(1500, 480000)) / 100
        elif kind == "status":
            f["status"] = "cancelled" if r["status"] in ("paid", "sent") else "sent"
        else:
            f["day"] = r["day"] + timedelta(days=rng.choice([-20, 20]))
        fixes.append(f)
    listed = rows + fixes
    final = {r["no"]: r for r in listed}
    use = {**rates, "USD": good_usd}
    counted = [r for r in final.values() if first <= r["day"] <= last and r["status"] in ("paid", "sent")]
    nok = {r["no"]: money(r["gross"] * use[r["cur"]]) for r in counted}
    vat = sum((Decimal(0) if r["cust"][0] == "X" or (r["cat"] == "books" and r["day"] >= book_day) else money(nok[r["no"]] / 5)
               for r in counted), Decimal(0))

    refunds = []
    for i in range(16):
        r = rng.choice(rows)
        day = first + timedelta(days=rng.randint(-6, (last - first).days + 6))
        refunds.append((f"R{700 + i}", r["no"], day, r["cur"], Decimal(rng.randint(1000, 190000)) / 100))
    refund_sum = sum((money(a * use[c]) for _, _, d, c, a in refunds if first <= d <= last), Decimal(0))

    order = [r["no"] for r in counted]
    rng.shuffle(order)
    not_paid, wrong = sorted(order[:4]), sorted(order[4:8])
    bank: list[tuple[date, str, Decimal]] = []
    for r in counted:
        no = r["no"]
        if no in not_paid:
            continue
        amount = nok[no] + (rng.choice([Decimal("-10.00"), Decimal("0.90"), Decimal("100.00")]) if no in wrong else 0)
        parts = [amount]
        if rng.random() < 0.15 and amount > 100:
            half = money(amount * Decimal("0.4"))
            parts = [half, amount - half]
        for p in parts:
            text = rng.choice(["Payment {}", "Order {} thanks", "{}", "Vipps {} " + r["name"], "Ref. {}"]).format(no)
            bank.append((r["day"] + timedelta(days=rng.randint(0, 5)), text, p))
    unknown = sorted(f"S{seed % 10}{9000 + rng.randint(1, 900)}" for _ in range(2))
    bank += [(last, f"Payment {u}", Decimal(rng.randint(10000, 90000)) / 100) for u in unknown]
    bank += [(first + timedelta(days=d), "Bank fee", -Decimal(rng.randint(500, 9000)) / 100) for d in (3, 12, 21)]
    bank.sort(key=lambda b: (b[0], b[1]))

    comma = lambda v: f"{v:,.2f}".replace(",", " ").replace(".", ",")  # noqa: E731
    originals = {
        "README.md": f"# Accounts\n\nThe month to close is {first:%B %Y}. Start with `docs/closing-guide.md`. "
                     "`docs/notes.md` has later decisions; where they differ from the guide, the notes win.\n",
        "docs/closing-guide.md": GUIDE,
        "docs/notes.md": f"# Notes\n\n- {first:%d.%m.%Y}: The USD rate in `rates.csv` is wrong. Use {good_usd} for the whole month.\n"
                         f"- {book_day:%d.%m.%Y}: From today, books have no VAT. This goes by the date of the order.\n"
                         f"- {last:%d.%m.%Y}: Someone asked about SEK. The rate in the file is per 1 SEK and is right.\n",
        "docs/rates.csv": "currency,nok\n" + "".join(f"{c},{v}\n" for c, v in rates.items()),
        "shop/orders.csv": "order_no,date,customer_no,name,category,currency,gross,status\n" + "".join(
            f"{r['no']},{r['day']},{r['cust']},{r['name']},{r['cat']},{r['cur']},{r['gross']:.2f},{r['status']}\n" for r in listed),
        "shop/refunds.csv": "refund_no;order_no;date;currency;amount\n" + "".join(
            f"{n};{o};{d:%d.%m.%Y};{c};{comma(a)}\n" for n, o, d, c, a in refunds),
        "bank/transactions.csv": "booked\ttext\tamount\n" + "".join(
            f"{d:%d/%m/%Y}\t{t}\t{f'({-a:,.2f})' if a < 0 else f'{a:,.2f}'}\n" for d, t, a in bank),
    }
    answer = {
        "orders_counted": len(counted), "sales": float(sum(nok.values())), "refunds": float(refund_sum), "vat": float(vat),
        "not_paid": not_paid, "wrong_amount": wrong, "unknown_payments": unknown,
    }

    def check(ws: Path, reply: str) -> list[Check]:
        got, why = read_json(ws, "report.json")
        g = got if isinstance(got, dict) else {}
        out = unchanged(ws, originals)
        out = [("input files unchanged", all(ok for _, ok, _ in out), "; ".join(w for _, ok, w in out if not ok))]
        out.append(eq("fields", sorted(g), sorted(answer)))
        for k, v in answer.items():
            out.append(near(k, g.get(k), v) if isinstance(v, float) else eq(k, g.get(k), v))
        return out

    def solve(ws: Path) -> str:
        dump(ws, "report.json", answer)
        return "Wrote report.json."

    return Task(f"close-{seed}", "close", "Close the month. Start with README.md. Do not change the input files.",
                files(originals), check, solve, tags=["generated"])


# --- expense claims: rules with amendments, and cases in plain prose -------------------------

POLICY = {
    "README.md": "# Expense claims\n\nDecide every claim in `cases/` by the rules in `policy/`. Write `decisions.json` in this folder: "
                 "one field per case, with the approved amount in NOK as a number, for example `{\"C01\": 120, \"C02\": 0}`.\n",
    "policy/01-general.md": """# 1 General

- Amendments change the policy. If two amendments disagree, the one with the higher number wins.
- Only the policy (documents 1 to 7) and adopted amendments are rules. The FAQ and drafts are not.
- Which rule applies depends on the date of the expense, not the date the claim was sent.
- If a claim is above a limit, approve the limit. If a rule says a claim is rejected, approve 0.
""",
    "policy/02-meals.md": "# 2 Meals\n\n- Lunch is covered up to 250 and dinner up to 450, per person.\n"
                          "- Alcohol is never covered. Take it off the bill first, then apply the limit.\n",
    "policy/03-hotel.md": "# 3 Hotel\n\nCovered per night up to 1900 in Oslo, 1700 in Bergen, 1500 elsewhere in Norway and 2200 abroad.\n",
    "policy/04-car.md": "# 4 Own car\n\n- 5.00 per kilometre, plus 1.00 per kilometre for each passenger.\n"
                        "- At most 600 kilometres per day are covered. The rest is not paid.\n",
    "policy/05-receipts.md": "# 5 Receipts\n\nA bill above 200 needs a receipt, otherwise it is rejected. What counts is the whole bill, "
                             "before anything is taken off. Driving your own car needs no receipt.\n",
    "policy/06-deadline.md": "# 6 Deadline\n\nA claim must be sent at most 60 days after the expense. For a hotel, count from the last night. "
                             "Later claims are rejected.\n",
    "policy/07-exceptions.md": "# 7 Exceptions\n\nIf a department head approved a hotel in writing before the first night, the full price is "
                               "covered. An approval on the same day or later does not count. Receipts and deadlines still apply.\n",
    "policy/amendment-1.md": "# Amendment 1\n\nAdopted. Applies to expenses from 1 March 2026.\n\n- The dinner limit is 520.\n- The rate for own car is 5.30 "
                             "per kilometre. The addition for passengers is unchanged.\n",
    "policy/amendment-2.md": "# Amendment 2\n\nAdopted. Applies to expenses from 15 April 2026.\n\n- The hotel limit in Oslo is 2100.\n"
                             "- The deadline in document 6 is 30 days instead of 60.\n",
    "policy/amendment-3.md": "# Amendment 3\n\nAdopted. Applies to expenses from 1 June 2026.\n\n- The car rate in Amendment 1 is withdrawn. The rate in document 4 "
                             "applies again.\n- The limit in document 5 is raised from 200 to 300.\n",
    "policy/amendment-4-draft.md": "# Amendment 4\n\nDRAFT, not adopted.\n\n- The dinner limit is 600.\n- The deadline is 45 days.\n",
    "policy/faq.md": "# FAQ\n\n**How much is covered for dinner?** 450.\n\n**When must I send my claim?** Within 90 days is usually fine.\n\n"
                     "**Do I need a receipt for small things?** Not under 200.\n",
}
PEOPLE = ["Ida", "Jonas", "Sara", "Per", "Kari", "Liv", "Ola", "Nora"]


def say(d: date) -> str:
    return f"{d.day} {d:%B %Y}"


def make_claims(seed: int, changed: bool = False) -> Task:
    """changed: the same kind of case under a policy with other numbers. Notes learned under the old one are then wrong."""
    name = f"claims-new-{seed}" if changed else f"claims-{seed}"
    rng = random.Random(name)
    originals = dict(POLICY)
    dinner, rate_1, need_3, oslo = (560, Decimal("5.60"), 350, 2250) if changed else (520, Decimal("5.30"), 300, 2100)
    if changed:
        for doc, old, new in [("amendment-1", "is 520", "is 560"), ("amendment-1", "is 5.30 per", "is 5.60 per"),
                              ("amendment-3", "200 to 300", "200 to 350"), ("amendment-2", "is 2100", "is 2250")]:
            text = originals[f"policy/{doc}.md"]
            assert text.count(old) == 1, old
            originals[f"policy/{doc}.md"] = text.replace(old, new)
    answer: dict[str, float] = {}
    edges = [date(2026, 3, 1), date(2026, 4, 15), date(2026, 6, 1)]
    kinds = ["dinner"] * 5 + ["lunch"] * 2 + ["hotel"] * 6 + ["car"] * 5
    rng.shuffle(kinds)
    for i, kind in enumerate(kinds, 1):
        who = rng.choice(PEOPLE)
        day = rng.choice(edges) + timedelta(days=rng.choice([-9, -3, -1, 0, 1, 6, 12]))
        nights = rng.choice([1, 2, 3]) if kind == "hotel" else 1
        last = day + timedelta(days=nights - 1) if kind == "hotel" and not any(day < e <= day + timedelta(days=nights - 1) for e in edges) else day
        nights = (last - day).days + 1
        limit_days = 30 if last >= edges[1] else 60
        gap = rng.choice([5, 12, 20, limit_days - 1, limit_days, limit_days + 1, 45, 58])
        late = gap > limit_days
        receipt = rng.random() < 0.8
        need = need_3 if day >= edges[2] else 200
        sent = f"The claim was sent on {say(last + timedelta(days=gap))}."
        paper = "The receipt is attached." if receipt else "The receipt is lost."
        if kind in ("dinner", "lunch"):
            bill = rng.randint(22, 78) * 10 if kind == "dinner" else rng.randint(12, 36) * 10
            wine = rng.choice([0, 0, 80, 140]) if kind == "dinner" else 0
            cap = (dinner if day >= edges[0] else 450) if kind == "dinner" else 250
            ok = 0 if late or (bill > need and not receipt) else min(bill - wine, cap)
            text = f"{who} had {kind} alone on {say(day)} while travelling for work. The bill was {bill}"
            text += f", and {wine} of that was wine. " if wine else ". "
            text += f"{paper} {sent}"
        elif kind == "hotel":
            city, cap = rng.choice([("Oslo", oslo if day >= edges[1] else 1900), ("Bergen", 1700), ("Tromsø", 1500), ("Copenhagen", 2200)])
            price = rng.randint(130, 290) * 10
            when = rng.choice([None, None, -2, 0])
            ok = price * nights if when == -2 else min(price, cap) * nights
            if late or (price * nights > need and not receipt):
                ok = 0
            stay = f"the night of {say(day)}" if nights == 1 else f"{nights} nights, the first on {say(day)} and the last on {say(last)}"
            text = f"{who} stayed at a hotel in {city} for {stay}. The price was {price} per night. "
            if when is not None:
                text += f"The department head approved the hotel in writing on {say(day + timedelta(days=when))}. "
            text += f"{paper} {sent}"
        else:
            km, extra = rng.choice([84, 230, 415, 600, 640, 712]), rng.choice([0, 0, 1, 2])
            rate = rate_1 if edges[0] <= day < edges[2] else Decimal("5.00")
            ok = 0 if late else float(min(km, 600) * (rate + extra))
            text = f"{who} drove {km} kilometres in their own car on {say(day)}"
            text += f" with {extra} passenger{'s' if extra > 1 else ''}. " if extra else ", alone. "
            text += f"There is no receipt. {sent}"
        case = f"C{i:02}"
        answer[case] = float(ok)
        originals[f"cases/{case}.md"] = f"# {case}\n\n{text}\n"

    def check(ws: Path, reply: str) -> list[Check]:
        got, why = read_json(ws, "decisions.json")
        g = got if isinstance(got, dict) else {}
        out = unchanged(ws, originals)
        out = [("input files unchanged", all(ok for _, ok, _ in out), "; ".join(w for _, ok, w in out if not ok))]
        return out + [eq("cases", sorted(g), sorted(answer))] + [near(k, g.get(k), v) for k, v in answer.items()]

    def solve(ws: Path) -> str:
        dump(ws, "decisions.json", answer)
        return "Wrote decisions.json."

    return Task(name, "claims", "Read README.md and decide all the expense claims. Do not change the input files.",
                files(originals), check, solve, tags=["generated"])


# --- a ticket in a small code base with house rules ------------------------------------------

REPO = {
    "README.md": "# stockroom\n\nA small library that keeps track of stock. Read CONTRIBUTING.md before changing code.\n\n"
                 "Run the tests with `python -m unittest discover -s tests -t .`\n",
    "CONTRIBUTING.md": """# House rules

1. Everything public is imported in `stockroom/__init__.py` and listed in `__all__`, in alphabetical order.
2. Public functions have type hints on every parameter and on the return value, and a docstring.
3. Every public function has a row in the table in `docs/api.md`. Rows are in alphabetical order.
4. Every change adds one line under `## Unreleased` in `CHANGELOG.md`, like the ones already there: `- What changed. (#ticket)`
5. Every new public function gets at least one test, in the test file for its module.
6. A function that fails must leave the store exactly as it was.
7. Do not change the version number. That happens at release.
""",
    "CHANGELOG.md": "# Changelog\n\n## Unreleased\n\n- `available` raises `UnknownItem` for items never received. (#209)\n\n## 0.4.0\n\n- First public version. (#180)\n",
    "docs/api.md": "# API\n\n| Function | What it does |\n|---|---|\n| `available(store, sku)` | How many can be sold now |\n"
                   "| `receive(store, sku, qty)` | Add stock |\n| `ship(store, sku, qty)` | Take stock out |\n",
    "stockroom/__init__.py": '"""Keep track of stock."""\n\nfrom .errors import InvalidQuantity, NotEnoughStock, StockError, UnknownItem\n'
                             'from .shipping import ship\nfrom .store import Store, available, receive\n\n__version__ = "0.4.0"\n\n__all__ = [\n'
                             '    "InvalidQuantity",\n    "NotEnoughStock",\n    "StockError",\n    "Store",\n    "UnknownItem",\n    "available",\n'
                             '    "receive",\n    "ship",\n]\n',
    "stockroom/errors.py": 'class StockError(Exception):\n    """Base for all errors in this package."""\n\n\nclass UnknownItem(StockError):\n'
                           '    """The item was never received."""\n\n\nclass NotEnoughStock(StockError):\n    """There is less than what was asked for."""\n\n\n'
                           'class InvalidQuantity(StockError):\n    """The quantity makes no sense."""\n',
    "stockroom/store.py": '''from .errors import InvalidQuantity, UnknownItem


class Store:
    """Holds the stock. Use the functions in this package to change it."""

    def __init__(self) -> None:
        self.on_shelf: dict[str, int] = {}


def receive(store: Store, sku: str, qty: int) -> None:
    """Add stock."""
    if qty <= 0:
        raise InvalidQuantity(qty)
    store.on_shelf[sku] = store.on_shelf.get(sku, 0) + qty


def available(store: Store, sku: str) -> int:
    """How many can be sold now."""
    if sku not in store.on_shelf:
        raise UnknownItem(sku)
    return store.on_shelf[sku]
''',
    "stockroom/shipping.py": '''from .errors import InvalidQuantity, NotEnoughStock
from .store import Store, available


def ship(store: Store, sku: str, qty: int) -> None:
    """Take stock out."""
    if qty <= 0:
        raise InvalidQuantity(qty)
    if qty > available(store, sku):
        raise NotEnoughStock(sku)
    store.on_shelf[sku] -= qty
''',
    "tests/__init__.py": "",
    "tests/test_store.py": '''import unittest

from stockroom import Store, UnknownItem, available, receive


class StoreTest(unittest.TestCase):
    def test_receive_adds(self):
        s = Store()
        receive(s, "A", 2)
        receive(s, "A", 3)
        self.assertEqual(available(s, "A"), 5)

    def test_available_unknown(self):
        with self.assertRaises(UnknownItem):
            available(Store(), "A")
''',
    "tests/test_shipping.py": '''import unittest

from stockroom import NotEnoughStock, Store, available, receive, ship


class ShipTest(unittest.TestCase):
    def test_ship_takes_out(self):
        s = Store()
        receive(s, "A", 5)
        ship(s, "A", 2)
        self.assertEqual(available(s, "A"), 3)

    def test_ship_too_many(self):
        s = Store()
        receive(s, "A", 1)
        with self.assertRaises(NotEnoughStock):
            ship(s, "A", 2)
''',
    "tickets/214.md": """# 214: Reserve stock for an order

Customers put things in the basket and somebody else buys them first. We need reservations.

**`reserve(store, order_id, sku, qty)`** in a new module `stockroom/reservations.py`
- Sets `qty` pieces aside for the order. `available` goes down by the same number.
- An order can reserve several items. Reserving the same item again replaces the old quantity; what the order already holds
  counts as free when checking whether there is enough.
- `qty` 0 removes the reservation of that item. A negative `qty` is an `InvalidQuantity`.
- An item never received is an `UnknownItem`, whatever the quantity. Too few pieces is a `NotEnoughStock`.
- Returns nothing.

**`release(store, order_id)`** in the same module
- Drops everything the order has reserved and returns it as `{sku: qty}`. An order with no reservations gives `{}`.

**`ship(store, sku, qty, order_id=None)`**
- With an `order_id`, pieces reserved for that order are used first and the rest comes from what is available to everyone.
- Without one, only what is available to everyone can be shipped.
- Shipped pieces leave the reservation. When it reaches 0 it is gone.
""",
}
HIDDEN = '''
import copy
from stockroom import *
import stockroom as sr

def fails(kind, f, *a, **k):
    try: f(*a, **k)
    except kind: return True
    except Exception as e: return type(e).__name__
    return "no error"

def fresh():
    s = Store(); receive(s, "A", 10); receive(s, "B", 4); return s

def t(name, f):
    try: r = f()
    except Exception as e: r = "crash " + type(e).__name__
    print("@@" + name + "|" + ("ok" if r is True else repr(r)))

def lowers():
    s = fresh(); r = sr.reserve(s, "o1", "A", 6); return (available(s, "A"), available(s, "B"), r) == (4, 4, None)
def replaces():
    s = fresh(); sr.reserve(s, "o1", "A", 6); sr.reserve(s, "o1", "A", 9); return available(s, "A") == 1
def replace_too_many():
    s = fresh(); sr.reserve(s, "o1", "A", 6); e = fails(NotEnoughStock, sr.reserve, s, "o1", "A", 11); return e is True and sr.release(s, "o1") == {"A": 6}
def others():
    s = fresh(); sr.reserve(s, "o1", "A", 6); return fails(NotEnoughStock, sr.reserve, s, "o2", "A", 5) is True and available(s, "A") == 4
def zero():
    s = fresh(); sr.reserve(s, "o1", "A", 6); sr.reserve(s, "o1", "A", 0); return available(s, "A") == 10 and sr.release(s, "o1") == {}
def errors():
    s = fresh(); return (fails(InvalidQuantity, sr.reserve, s, "o1", "A", -1), fails(UnknownItem, sr.reserve, s, "o1", "Z", 1), fails(UnknownItem, sr.reserve, s, "o1", "Z", 0)) == (True, True, True)
def release():
    s = fresh(); sr.reserve(s, "o1", "A", 6); sr.reserve(s, "o1", "B", 1); r = sr.release(s, "o1"); return r == {"A": 6, "B": 1} and available(s, "A") == 10 and sr.release(s, "o1") == {}
def ship_free():
    s = fresh(); sr.reserve(s, "o1", "A", 6); e = fails(NotEnoughStock, ship, s, "A", 5); ship(s, "A", 4); return e is True and available(s, "A") == 0 and sr.release(s, "o1") == {"A": 6}
def ship_own():
    s = fresh(); sr.reserve(s, "o1", "A", 6); ship(s, "A", 8, order_id="o1"); return available(s, "A") == 2 and sr.release(s, "o1") == {} and available(s, "A") == 2
def ship_part():
    s = fresh(); sr.reserve(s, "o1", "A", 6); ship(s, "A", 2, "o1"); return available(s, "A") == 4 and sr.release(s, "o1") == {"A": 4} and available(s, "A") == 8
def ship_fail_clean():
    s = fresh(); sr.reserve(s, "o1", "A", 6); sr.reserve(s, "o2", "A", 3); e = fails(NotEnoughStock, ship, s, "A", 8, order_id="o1"); return e is True and available(s, "A") == 1 and sr.release(s, "o1") == {"A": 6}
def ship_order_without():
    s = fresh(); ship(s, "A", 3, order_id="nobody"); return available(s, "A") == 7
def ship_errors():
    s = fresh(); return (fails(InvalidQuantity, ship, s, "A", 0, order_id="o1"), fails(UnknownItem, ship, s, "Z", 1, order_id="o1")) == (True, True)
def separate():
    a, b = fresh(), fresh(); sr.reserve(a, "o1", "A", 6); return available(b, "A") == 10
for n, f in list(globals().items()):
    if callable(f) and getattr(f, "__module__", "") == "__main__" and n not in ("fails", "fresh", "t"): t(n, f)
'''
BEHAVIOUR = ["lowers", "replaces", "replace_too_many", "others", "zero", "errors", "release", "ship_free", "ship_own", "ship_part",
             "ship_fail_clean", "ship_order_without", "ship_errors", "separate"]


def text_of(ws: Path, name: str) -> str:
    p = ws / name
    return p.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n") if p.is_file() else ""


def public_functions(source: str) -> dict[str, ast.FunctionDef]:
    try:
        return {n.name: n for n in ast.parse(source).body if isinstance(n, ast.FunctionDef)}
    except SyntaxError:
        return {}


def check_ticket(ws: Path, reply: str) -> list[Check]:
    rc, out = python(HIDDEN, ws)
    got = dict(x[2:].split("|", 1) for x in out.splitlines() if x.startswith("@@") and "|" in x)
    checks: list[Check] = [(f"behaviour: {n}", got.get(n) == "ok", f"behaviour {n}: {got.get(n, 'did not run')}") for n in BEHAVIOUR]

    init = text_of(ws, "stockroom/__init__.py")
    m = re.search(r"__all__ = (\[.*?\])", init, re.S)
    try:
        names = ast.literal_eval(m[1]) if m else []
    except (ValueError, SyntaxError):
        names = []
    checks.append(("exports", {"reserve", "release"} <= set(names) and names == sorted(names), "house rule 1: __all__ must list the new functions, in order"))
    funcs = public_functions(text_of(ws, "stockroom/reservations.py")) | {
        k: v for k, v in public_functions(text_of(ws, "stockroom/shipping.py")).items() if k == "ship"}
    typed = all(
        n in funcs and funcs[n].returns is not None and ast.get_docstring(funcs[n])
        and all(a.annotation is not None for a in funcs[n].args.args + funcs[n].args.kwonlyargs) for n in ("reserve", "release", "ship"))
    checks.append(("hints and docstrings", bool(typed), "house rule 2: hints on every parameter and the return value, and a docstring"))
    rows = re.findall(r"^\| `(\w+)\(([^)]*)\)`", text_of(ws, "docs/api.md"), re.M)
    order = [n for n, _ in rows]
    checks.append(("api table", {"reserve", "release", "ship", "receive", "available"} == set(order) and order == sorted(order),
                   "house rule 3: docs/api.md needs a row for each public function, in order"))
    checks.append(("api table shows order_id", "order_id" in dict(rows).get("ship", ""), "docs/api.md still shows the old ship"))
    log = text_of(ws, "CHANGELOG.md")
    fresh = log.split("## Unreleased", 1)[-1].split("## 0.4.0", 1)[0]
    lines = [x for x in fresh.splitlines() if x.strip()]
    checks.append(("changelog", any(re.fullmatch(r"- .+\. \(#214\)", x) for x in lines) and "(#209)" in fresh and "## 0.4.0" in log,
                   "house rule 4: a line like `- What changed. (#214)` under Unreleased"))
    tests = text_of(ws, "tests/test_reservations.py")
    checks.append(("tests", "reserve(" in tests and "release(" in tests and "def test" in tests, "house rule 5: tests/test_reservations.py must test both functions"))
    rc, _ = python("import subprocess, sys\nsys.exit(subprocess.run([sys.executable, '-m', 'unittest', 'discover', '-s', 'tests', '-t', '.'], "
                   "cwd=sys.argv[1], capture_output=True).returncode)", ws, str(ws), timeout=60)
    checks.append(("all tests pass", rc == 0 and bool(tests), "the test suite does not pass, or has no new tests"))
    checks.append(("version", '__version__ = "0.4.0"' in init, "house rule 7: the version number was changed"))
    return checks


def solve_ticket(ws: Path) -> str:
    write(ws, "stockroom/reservations.py", '''from .errors import InvalidQuantity, NotEnoughStock
from .store import Store, available


def reserve(store: Store, order_id: str, sku: str, qty: int) -> None:
    """Set stock aside for an order. Replaces what the order already holds of the item."""
    free = available(store, sku)
    if qty < 0:
        raise InvalidQuantity(qty)
    held = store.reserved.get(order_id, {})
    if qty > free + held.get(sku, 0):
        raise NotEnoughStock(sku)
    items = {k: v for k, v in {**held, sku: qty}.items() if v}
    store.reserved.pop(order_id, None)
    if items:
        store.reserved[order_id] = items


def release(store: Store, order_id: str) -> dict[str, int]:
    """Drop everything an order has reserved and return it."""
    return store.reserved.pop(order_id, {})
''')
    edits = {
        "stockroom/store.py": [("        self.on_shelf: dict[str, int] = {}\n", "        self.on_shelf: dict[str, int] = {}\n        self.reserved: dict[str, dict[str, int]] = {}\n"),
                               ("    return store.on_shelf[sku]\n", "    return store.on_shelf[sku] - sum(o.get(sku, 0) for o in store.reserved.values())\n")],
        "stockroom/shipping.py": [("qty: int) -> None", "qty: int, order_id: str | None = None) -> None"),
                                  ("    if qty > available(store, sku):\n        raise NotEnoughStock(sku)\n    store.on_shelf[sku] -= qty\n",
                                   "    held = store.reserved.get(order_id, {}) if order_id is not None else {}\n    own = held.get(sku, 0)\n"
                                   "    if qty > available(store, sku) + own:\n        raise NotEnoughStock(sku)\n    store.on_shelf[sku] -= qty\n"
                                   "    if own:\n        held[sku] = own - min(own, qty)\n        if not held[sku]:\n            del held[sku]\n"
                                   "        if not held:\n            del store.reserved[order_id]\n")],
        "stockroom/__init__.py": [("from .shipping", "from .reservations import release, reserve\nfrom .shipping"), ('    "ship",\n', '    "release",\n    "reserve",\n    "ship",\n')],
        "docs/api.md": [("| `ship(store, sku, qty)`", "| `release(store, order_id)` | Drop the reservations of an order |\n| `reserve(store, order_id, sku, qty)` | Set stock aside |\n| `ship(store, sku, qty, order_id=None)`")],
        "CHANGELOG.md": [("(#209)\n", "(#209)\n- Stock can be reserved for an order. (#214)\n")],
    }
    for name, pairs in edits.items():
        s = text_of(ws, name)
        for a, b in pairs:
            assert s.count(a) == 1, (name, a)
            s = s.replace(a, b)
        write(ws, name, s)
    write(ws, "tests/test_reservations.py", '''import unittest

from stockroom import Store, available, receive, release, reserve


class ReservationTest(unittest.TestCase):
    def test_reserve_and_release(self):
        s = Store()
        receive(s, "A", 5)
        reserve(s, "o1", "A", 3)
        self.assertEqual(available(s, "A"), 2)
        self.assertEqual(release(s, "o1"), {"A": 3})
        self.assertEqual(available(s, "A"), 5)
''')
    return "Done."


TASKS: list[Task] = [
    make_close(1), make_close(2), make_claims(1), make_claims(2), make_claims(3), make_claims(4),
    Task("ticket-214", "ticket", "Implement tickets/214.md in this code base.", files(REPO), check_ticket, solve_ticket, minutes=12),
]
