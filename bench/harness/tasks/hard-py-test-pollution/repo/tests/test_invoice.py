import datetime
import unittest
from decimal import Decimal

from ledgerly.customers import Customer
from ledgerly.invoice import Invoice
from ledgerly.items import LineItem
from ledgerly.money import CurrencyMismatch, Money
from ledgerly.tax import TaxTable, ZeroRatedTable
from ledgerly.terms import NET_14

WEBER = Customer(12, "Buchhandlung Weber", "DE", locale="de_DE", currency="EUR")


def eur(amount):
    return Money.of(amount, "EUR")


class InvoiceTest(unittest.TestCase):
    def make(self, **kwargs):
        return Invoice(WEBER, "INV-2026-0001", datetime.date(2026, 1, 15), **kwargs)

    def test_totals_with_two_rates(self):
        invoice = self.make(tax_table=TaxTable())
        invoice.add_line(LineItem("Road atlas", 4, eur("24.90"), category="books"))
        invoice.add_line(LineItem("Map case", 2, eur("18.50")))
        invoice.add_line(LineItem("Coffee beans", 3, eur("7.99"), category="food"))
        self.assertEqual(invoice.subtotal(), eur("160.57"))
        self.assertEqual(
            list(invoice.tax_breakdown().items()),
            [(Decimal("0.19"), eur("7.03")), (Decimal("0.07"), eur("8.65"))],
        )
        self.assertEqual(invoice.tax_total(), eur("15.68"))
        self.assertEqual(invoice.total(), eur("176.25"))

    def test_tax_is_rounded_per_line(self):
        invoice = self.make()
        invoice.add_line(LineItem("Postcard", 1, eur("0.05"), category="books"))
        invoice.add_line(LineItem("Postcard", 1, eur("0.05"), category="books"))
        self.assertEqual(invoice.tax_total(), eur("0.00"))

    def test_discounted_line(self):
        invoice = self.make()
        invoice.add_line(LineItem("Globe", 10, eur("39.00"), discount="0.05"))
        self.assertEqual(invoice.subtotal(), eur("370.50"))
        self.assertEqual(invoice.total(), eur("440.90"))

    def test_zero_rated(self):
        invoice = self.make(tax_table=ZeroRatedTable())
        invoice.add_line(LineItem("Road atlas", 1, eur("24.90"), category="books"))
        self.assertEqual(invoice.total(), eur("24.90"))

    def test_currency_mismatch(self):
        invoice = self.make()
        with self.assertRaises(CurrencyMismatch):
            invoice.add_line(LineItem("Globe", 1, Money.of("39", "USD")))

    def test_due_date_and_lines_given_up_front(self):
        lines = [LineItem("Globe", 1, eur("39.00"))]
        invoice = self.make(terms=NET_14, lines=lines)
        self.assertEqual(invoice.due_date(), datetime.date(2026, 1, 29))
        self.assertEqual(len(invoice.lines), 1)
        self.assertIsNot(invoice.lines, lines)

    def test_empty_invoice(self):
        invoice = self.make()
        self.assertEqual(invoice.total(), eur("0"))
        self.assertEqual(invoice.tax_total(), eur("0"))


if __name__ == "__main__":
    unittest.main()
