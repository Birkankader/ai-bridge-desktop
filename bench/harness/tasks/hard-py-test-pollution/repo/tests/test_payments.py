import datetime
import unittest

from ledgerly.customers import Customer
from ledgerly.invoice import Invoice
from ledgerly.items import LineItem
from ledgerly.money import Money
from ledgerly.payments import Payment, allocate
from ledgerly.tax import ZeroRatedTable
from ledgerly.terms import NET_14

PRESS = Customer(40, "Lakeside Press", "US", currency="USD")


def usd(amount):
    return Money.of(amount, "USD")


def invoice(number, issued, amount, terms=None):
    inv = Invoice(PRESS, number, issued, tax_table=ZeroRatedTable(), terms=terms)
    inv.add_line(LineItem("Maps", 1, usd(amount)))
    return inv


class AllocateTest(unittest.TestCase):
    def test_oldest_due_first(self):
        older = invoice("INV-2026-0002", datetime.date(2026, 2, 1), "300")
        newer = invoice("INV-2026-0001", datetime.date(2026, 1, 25), "200", terms=NET_14)
        parts, left = allocate(Payment(datetime.date(2026, 3, 1), usd("350")), [older, newer])
        self.assertEqual(parts, {"INV-2026-0001": usd("200"), "INV-2026-0002": usd("150")})
        self.assertEqual(left, usd("0"))

    def test_overpayment_leaves_a_credit(self):
        only = invoice("INV-2026-0003", datetime.date(2026, 2, 1), "100")
        parts, left = allocate(Payment(datetime.date(2026, 3, 1), usd("130")), [only])
        self.assertEqual(parts, {"INV-2026-0003": usd("100")})
        self.assertEqual(left, usd("30"))

    def test_already_paid_invoices_are_skipped(self):
        first = invoice("INV-2026-0004", datetime.date(2026, 2, 1), "100")
        second = invoice("INV-2026-0005", datetime.date(2026, 2, 2), "100")
        parts, left = allocate(
            Payment(datetime.date(2026, 3, 1), usd("60")), [first, second],
            already_paid={"INV-2026-0004": usd("100")},
        )
        self.assertEqual(parts, {"INV-2026-0005": usd("60")})
        self.assertEqual(left, usd("0"))


if __name__ == "__main__":
    unittest.main()
