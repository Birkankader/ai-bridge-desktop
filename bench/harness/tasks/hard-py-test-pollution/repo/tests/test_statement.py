import datetime
import unittest

from ledgerly import crossborder
from ledgerly.customers import Customer
from ledgerly.invoice import Invoice
from ledgerly.items import LineItem
from ledgerly.money import CurrencyMismatch, Money
from ledgerly.payments import Payment
from ledgerly.render.text import render_statement
from ledgerly.statement import Statement
from ledgerly.tax import ZeroRatedTable

PRESS = Customer(40, "Lakeside Press", "US", currency="USD")


def eur(amount):
    return Money.of(amount, "EUR")


def usd(amount):
    return Money.of(amount, "USD")


def press_invoice(number, issued, amount):
    invoice = Invoice(PRESS, number, issued, tax_table=ZeroRatedTable())
    invoice.add_line(LineItem("Wall maps", 1, usd(amount)))
    return invoice


class StatementTest(unittest.TestCase):
    def test_balance_and_text_for_private_customer_in_ireland(self):
        customer = Customer(31, "Siobhan Brennan", "IE", locale="en_IE", currency="EUR")
        first = Invoice(customer, "INV-2026-0007", datetime.date(2026, 3, 2), tax_table=crossborder.tax_table_for(customer))
        first.add_line(LineItem("Atlas of Ireland", 3, eur("40.00"), category="books"))
        first.add_line(LineItem("Bookbinding workshop", 1, eur("450.00"), category="services"))
        second = Invoice(customer, "INV-2026-0011", datetime.date(2026, 4, 6), tax_table=crossborder.tax_table_for(customer))
        second.add_line(LineItem("Map restoration", 2, eur("900.00"), category="services"))
        second.add_line(LineItem("Archival sleeves", 10, eur("2.50")))
        payment = Payment(datetime.date(2026, 3, 20), eur("663.90"), "SEPA-0320")
        statement = Statement(customer, [first, second], [payment])

        self.assertEqual(first.total(), eur("663.90"))
        self.assertEqual(statement.balance(), eur("2171.75"))
        lines = render_statement(statement).splitlines()
        self.assertEqual(lines[-1], "Balance due: €2,171.75")
        self.assertEqual(lines[0], "Statement for Siobhan Brennan")

    def test_entries_by_date_payments_negative(self):
        first = press_invoice("INV-2026-0002", datetime.date(2026, 2, 1), "300")
        second = press_invoice("INV-2026-0003", datetime.date(2026, 2, 20), "120")
        paid = Payment(datetime.date(2026, 2, 20), usd("300"), "ACH 5521")
        statement = Statement(PRESS, [second, first], [paid])
        self.assertEqual(
            [(e.reference, e.amount) for e in statement.entries()],
            [("INV-2026-0002", usd("300")), ("INV-2026-0003", usd("120")), ("ACH 5521", usd("-300"))],
        )
        self.assertEqual(statement.balance(), usd("120"))

    def test_rendered_statement(self):
        statement = Statement(
            PRESS,
            [press_invoice("INV-2026-0002", datetime.date(2026, 2, 1), "1300")],
            [Payment(datetime.date(2026, 2, 20), usd("1000"), "ACH 5521")],
        )
        self.assertEqual(render_statement(statement), "\n".join([
            "Statement for Lakeside Press",
            "",
            "Date        Reference      Description                 Amount",
            "----------  -------------  ----------------------  ----------",
            "2026-02-01  INV-2026-0002  Invoice due 2026-03-03   $1,300.00",
            "2026-02-20  ACH 5521       Payment received        -$1,000.00",
            "",
            "Balance due: $300.00",
        ]))

    def test_overdue(self):
        first = press_invoice("INV-2026-0002", datetime.date(2026, 2, 1), "300")
        second = press_invoice("INV-2026-0003", datetime.date(2026, 2, 20), "120")
        statement = Statement(PRESS, [first, second], [Payment(datetime.date(2026, 3, 1), usd("100"), "")])
        self.assertEqual(statement.overdue(datetime.date(2026, 3, 10)), usd("200"))
        self.assertEqual(statement.overdue(datetime.date(2026, 3, 1)), usd("0"))

    def test_other_currencies_are_rejected(self):
        with self.assertRaises(CurrencyMismatch):
            Statement(PRESS, [], [Payment(datetime.date(2026, 3, 1), eur("1"), "")])


if __name__ == "__main__":
    unittest.main()
