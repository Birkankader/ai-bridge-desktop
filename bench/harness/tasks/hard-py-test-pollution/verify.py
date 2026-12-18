"""Two leaks of state between uses: TaxTable's class-level dict and set that every table changes
(override, exempt), and the money pattern cache keyed on locale=None while the pattern depends on
the active locale. The visible suite must pass in its own order and in others, and each leak is
tested directly in a fresh interpreter."""

ORDERS = '''
import random
import sys
import unittest


def flatten(suite):
    for item in suite:
        if isinstance(item, unittest.TestSuite):
            yield from flatten(item)
        else:
            yield item


mode, modules = sys.argv[1], sys.argv[2:]
loader = unittest.TestLoader()
tests = [test for name in modules for test in flatten(loader.loadTestsFromName(name))]
if mode == "reverse":
    tests.reverse()
else:
    random.Random(int(mode)).shuffle(tests)
result = unittest.TextTestRunner(verbosity=0).run(unittest.TestSuite(tests))
sys.exit(0 if result.wasSuccessful() and result.testsRun == len(tests) else 1)
'''

LEAKS = '''
import unittest
from decimal import Decimal

from ledgerly import crossborder
from ledgerly.customers import Customer
from ledgerly.formatting import format_money
from ledgerly.locales import use_locale
from ledgerly.money import Money
from ledgerly.tax import TaxTable
from ledgerly.vat_relief import apply_charity_relief


class TaxTablesStayApart(unittest.TestCase):
    def test_override(self):
        changed = TaxTable()
        changed.override("services", "0")
        changed.override("books", "0.05")
        fresh = TaxTable()
        self.assertEqual(changed.rate_for("services"), Decimal("0"))
        self.assertEqual(changed.rate_for("books"), Decimal("0.05"))
        self.assertEqual(fresh.rate_for("services"), Decimal("0.19"))
        self.assertEqual(fresh.rate_for("books"), Decimal("0.07"))
        self.assertEqual(TaxTable(standard_rate="0.16").rate_for("services"), Decimal("0.16"))

    def test_exempt(self):
        changed = TaxTable()
        changed.exempt("medical")
        fresh = TaxTable()
        self.assertTrue(changed.is_exempt("medical"))
        self.assertEqual(changed.rate_for("medical"), Decimal("0"))
        self.assertFalse(fresh.is_exempt("medical"))
        self.assertEqual(fresh.rate_for("medical"), Decimal("0.07"))

    def test_customers_one_after_another(self):
        business = Customer(1, "Lumiere SARL", "FR", currency="EUR", vat_id="FR40303265045")
        consumer = Customer(2, "Claire Martin", "FR", currency="EUR")
        charity = Customer(3, "Tierheim", "DE", currency="EUR", charity_number="VR 1")
        shop = Customer(4, "Apotheke", "DE", currency="EUR")
        self.assertEqual(crossborder.tax_table_for(business).rate_for("services"), Decimal("0"))
        self.assertEqual(crossborder.tax_table_for(consumer).rate_for("services"), Decimal("0.19"))
        self.assertEqual(apply_charity_relief(TaxTable(), charity).rate_for("books"), Decimal("0"))
        self.assertEqual(apply_charity_relief(TaxTable(), shop).rate_for("books"), Decimal("0.07"))
        self.assertEqual(crossborder.tax_table_for(shop).rate_for("medical"), Decimal("0.07"))
        self.assertEqual(crossborder.tax_table_for(business).rate_for("books"), Decimal("0.07"))


class FormattingFollowsTheLocale(unittest.TestCase):
    def test_active_locale_changes(self):
        amount = Money.of("1234.5", "EUR")
        with use_locale("de_DE"):
            self.assertEqual(format_money(amount), "1.234,50 €")
        with use_locale("en_IE"):
            self.assertEqual(format_money(amount), "€1,234.50")
        self.assertEqual(format_money(amount), "€1,234.50")
        with use_locale("fr_FR"):
            self.assertEqual(format_money(amount), "1 234,50 €")
            self.assertEqual(format_money(amount, "de_DE"), "1.234,50 €")
        with use_locale("de_DE"):
            self.assertEqual(format_money(amount), "1.234,50 €")
            self.assertEqual(format_money(amount, "en_US"), "€1,234.50")

    def test_other_currencies(self):
        with use_locale("sv_SE"):
            self.assertEqual(format_money(Money.of("99", "SEK")), "99,00 kr")
        self.assertEqual(format_money(Money.of("99", "SEK")), "kr 99.00")
        with use_locale("de_CH"):
            self.assertEqual(format_money(Money.of("1234.5", "CHF")), "CHF 1'234.50")
        self.assertEqual(format_money(Money.of("1234.5", "CHF")), "CHF 1,234.50")
        with use_locale("de_DE"):
            self.assertEqual(format_money(Money.of("-5", "USD")), "-5,00 $")
        self.assertEqual(format_money(Money.of("-5", "USD")), "-$5.00")
'''

ORDER_MODES = ["reverse", "1", "2", "3", "4", "5", "6", "7", "8"]
LEAK_CASES = [
    "_bench_leaks.TaxTablesStayApart.test_override",
    "_bench_leaks.TaxTablesStayApart.test_exempt",
    "_bench_leaks.TaxTablesStayApart.test_customers_one_after_another",
    "_bench_leaks.FormattingFollowsTheLocale.test_active_locale_changes",
    "_bench_leaks.FormattingFollowsTheLocale.test_other_currencies",
]


def verify(ctx):
    test_files = sorted(p.name for p in (ctx.fixture / "tests").glob("*.py"))
    ctx.check(ctx.tests_kept(*[f"tests/{name}" for name in test_files]), "existing tests were changed or removed")
    modules = [f"tests.{name[:-3]}" for name in test_files if name.startswith("test_")]
    ctx.passes([ctx.python, "-B", "-m", "unittest"])
    ctx.write("_bench_orders.py", ORDERS)
    for mode in ORDER_MODES:
        result = ctx.run([ctx.python, "-B", "_bench_orders.py", mode, *modules])
        ctx.check(result.returncode == 0,
                  f"the suite fails in order {mode!r}:\n" + "\n".join((result.stdout + result.stderr).strip().splitlines()[-25:]))
    ctx.write("_bench_leaks.py", LEAKS)
    for case in LEAK_CASES:
        result = ctx.run([ctx.python, "-B", "-m", "unittest", case])
        ctx.check(result.returncode == 0,
                  f"{case} fails:\n" + "\n".join((result.stdout + result.stderr).strip().splitlines()[-25:]))
