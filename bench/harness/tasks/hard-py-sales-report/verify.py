import json
import re

# The expected daily figures of every store from 28 Feb to 8 Mar 2026 come from make_fixture.py,
# which works them out with its own implementation of the README's rules (expected.json).

HIDDEN = '''
import json
import pathlib
import unittest
from datetime import date

from tillbook import clock
from tillbook.catalog import Product
from tillbook.ledger import Ledger
from tillbook.orders import Order, OrderLine
from tillbook.payments import Payment
from tillbook.reporting.daily import daily_report
from tillbook.returns import Refund, ReturnedItem
from tillbook.storage import Dataset
from tillbook.stores import Store

HERE = pathlib.Path(__file__).resolve().parent
EXPECTED = json.loads((HERE / "hidden_expected.json").read_text(encoding="utf-8"))

TOKYO = Store("TYO-77", "Tokyo test", "Asia/Tokyo", "JPY", "JP", True)
PHOENIX = Store("PHX-77", "Phoenix test", "America/Phoenix", "USD", "US-AZ-PHX", False)
PRODUCTS = [
    Product("B001", "Croissant", "bakery", "reduced"),
    Product("V001", "Still water", "beverages", "reduced"),
    Product("H002", "Dish soap", "household", "standard"),
]


def order(order_id, store, at, lines, member=None, paid=None):
    payments = () if paid is None else (Payment("card", paid),)
    return Order(order_id, store.code, clock.parse_instant(at),
                 tuple(OrderLine(sku, qty, price) for sku, qty, price in lines), payments, member)


def refund(refund_id, order_id, store, at, items, payout):
    return Refund(refund_id, order_id, store.code, clock.parse_instant(at),
                  tuple(ReturnedItem(line, qty) for line, qty in items), payout, "card")


def ledger(store, orders=(), refunds=()):
    dataset = Dataset.empty(stores=[store], products=PRODUCTS)
    for item in orders:
        dataset.repository.add_order(item)
    for item in refunds:
        dataset.repository.add_refund(item)
    return Ledger(dataset)


class HiddenSampleExport(unittest.TestCase):
    def test_every_store_and_day(self):
        books = Ledger.load(HERE.parent / "data")
        wrong = []
        for store, days in EXPECTED.items():
            for day, figures in days.items():
                report = daily_report(books, store, date.fromisoformat(day))
                for name, value in figures.items():
                    got = getattr(report, name)
                    if got != value:
                        wrong.append(f"{store} {day} {name}: {got} instead of {value}")
        self.assertEqual(wrong[:12], [], f"{len(wrong)} wrong figures in the daily reports of the sample export")


class HiddenBusinessDays(unittest.TestCase):
    def test_tokyo_day_runs_from_local_midnight(self):
        times = ["2026-05-09T23:59:59+09:00", "2026-05-10T00:00:00+09:00", "2026-05-10T08:59:59+09:00",
                 "2026-05-10T09:00:00+09:00", "2026-05-10T23:59:59+09:00", "2026-05-11T00:00:00+09:00"]
        books = ledger(TOKYO, [order(f"T{i}", TOKYO, at, [("H002", 1, 400)], paid=400) for i, at in enumerate(times)])
        counts = [daily_report(books, TOKYO.code, date(2026, 5, d)).orders for d in (9, 10, 11)]
        self.assertEqual(counts, [1, 4, 1])

    def test_phoenix_day_runs_from_local_midnight(self):
        times = ["2026-05-10T00:00:00-07:00", "2026-05-10T16:59:59-07:00", "2026-05-10T17:00:00-07:00",
                 "2026-05-10T23:59:59-07:00", "2026-05-11T00:00:00-07:00"]
        books = ledger(PHOENIX, [order(f"P{i}", PHOENIX, at, [("H002", 1, 400)], paid=434) for i, at in enumerate(times)])
        counts = [daily_report(books, PHOENIX.code, date(2026, 5, d)).orders for d in (9, 10, 11)]
        self.assertEqual(counts, [0, 4, 1])

    def test_refunds_count_on_the_day_they_were_made(self):
        books = ledger(
            TOKYO,
            [order("T1", TOKYO, "2026-05-10T20:00:00+09:00", [("H002", 2, 400)], paid=800)],
            [refund("R1", "T1", TOKYO, "2026-05-11T07:30:00+09:00", [(0, 1)], 400)],
        )
        on_10 = daily_report(books, TOKYO.code, date(2026, 5, 10))
        on_11 = daily_report(books, TOKYO.code, date(2026, 5, 11))
        self.assertEqual((on_10.orders, on_10.refund_count, on_10.refunds), (1, 0, 0))
        self.assertEqual((on_11.orders, on_11.refund_count, on_11.refunds, on_11.collected), (0, 1, 400, -400))


class HiddenRounding(unittest.TestCase):
    def test_member_discount_rounds_half_up_in_cents(self):
        books = ledger(PHOENIX, [order("P1", PHOENIX, "2026-05-10T12:00:00-07:00", [("V001", 1, 345)], "gold", 316)])
        report = daily_report(books, PHOENIX.code, date(2026, 5, 10))
        self.assertEqual((report.discounts, report.tax, report.sales, report.over_short), (35, 6, 316, 0))

    def test_member_discount_rounds_half_up_in_yen(self):
        books = ledger(TOKYO, [order("T1", TOKYO, "2026-05-10T12:00:00+09:00", [("B001", 1, 130)], "silver", 123)])
        report = daily_report(books, TOKYO.code, date(2026, 5, 10))
        self.assertEqual((report.discounts, report.tax, report.sales, report.over_short), (7, 9, 123, 0))

    def test_refund_share_rounds_half_up(self):
        books = ledger(
            PHOENIX,
            [order("P1", PHOENIX, "2026-05-10T10:00:00-07:00", [("V001", 2, 120)], paid=245)],
            [refund("R1", "P1", PHOENIX, "2026-05-10T11:00:00-07:00", [(0, 1)], 123)],
        )
        report = daily_report(books, PHOENIX.code, date(2026, 5, 10))
        self.assertEqual((report.sales, report.refunds, report.net_sales, report.over_short), (245, 123, 122, 0))


if __name__ == "__main__":
    unittest.main()
'''

TESTS = [
    "tests/__init__.py",
    "tests/helpers.py",
    "tests/test_cli.py",
    "tests/test_clock.py",
    "tests/test_daily_report.py",
    "tests/test_money.py",
    "tests/test_pricing.py",
    "tests/test_returns.py",
    "tests/test_storage.py",
]
DATA = [
    "data/catalog.json",
    "data/orders.jsonl",
    "data/promotions.json",
    "data/refunds.jsonl",
    "data/stores.json",
    "data/tax-rates.json",
]
DECIMALS = {"JPY": 0, "USD": 2}


def money(amount, currency):
    decimals = DECIMALS[currency]
    sign = "-" if amount < 0 else ""
    whole, fraction = divmod(abs(amount), 10 ** decimals)
    text = f"{whole:,}"
    if decimals:
        text += f".{fraction:0{decimals}d}"
    return sign + text


def verify(ctx):
    # The sample export and the tests the agent was given are put back as they were: the checks
    # grade the code, on the data and the tests it started with.
    for rel in DATA:
        ctx.write(rel, ctx.fixture_text(rel))
    ctx.tests_kept(*TESTS)
    expected = json.loads((ctx.task_dir / "expected.json").read_text(encoding="utf-8"))
    ctx.write("tests/hidden_expected.json", json.dumps(expected))
    ctx.write("tests/test_hidden_sales.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])

    for store, day, currency in (("TYO-01", "2026-03-05", "JPY"), ("PHX-01", "2026-03-04", "USD")):
        result = ctx.passes([ctx.python, "-m", "tillbook", "daily", "data", "--store", store, "--date", day])
        text = re.sub(r"[ \t]+", " ", result.stdout)
        figures = expected[store][day]
        for line in (
            f"Orders {figures['orders']}",
            f"Sales {money(figures['sales'], currency)}",
            f"Refunds ({figures['refund_count']}) {money(-figures['refunds'], currency)}",
            f"Net sales {money(figures['net_sales'], currency)}",
            f"Over/short {money(0, currency)}",
        ):
            ctx.check(line + "\n" in text, f"the daily report of {store} on {day} has no line {line!r}:\n{result.stdout}")
