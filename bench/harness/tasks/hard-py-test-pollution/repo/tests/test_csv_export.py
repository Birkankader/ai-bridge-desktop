import datetime
import unittest

from ledgerly.customers import Customer
from ledgerly.invoice import Invoice
from ledgerly.items import LineItem
from ledgerly.money import Money
from ledgerly.render.csv_export import invoices_to_csv
from ledgerly.tax import TaxTable, ZeroRatedTable
from ledgerly.terms import NET_14


class CsvExportTest(unittest.TestCase):
    def test_two_invoices(self):
        weber = Customer(12, "Buchhandlung Weber", "DE", locale="de_DE", currency="EUR")
        press = Customer(40, "Lakeside Press", "US", currency="USD")
        first = Invoice(weber, "INV-2026-0003", datetime.date(2026, 2, 9), tax_table=TaxTable(), terms=NET_14)
        first.add_line(LineItem("Pocket atlas", 12, Money.of("9.95", "EUR"), category="books"))
        first.add_line(LineItem("Display stand", 1, Money.of("79.00", "EUR")))
        second = Invoice(press, "INV-2026-0004", datetime.date(2026, 2, 10), tax_table=ZeroRatedTable())
        second.add_line(LineItem("Wall map", 3, Money.of("120.00", "USD"), discount="0.1"))
        self.assertEqual(
            invoices_to_csv([first, second]),
            "number,issued,customer_id,currency,net,tax,total,due\n"
            "INV-2026-0003,2026-02-09,12,EUR,198.40,23.37,221.77,2026-02-23\n"
            "INV-2026-0004,2026-02-10,40,USD,324.00,0.00,324.00,2026-03-12\n",
        )

    def test_empty(self):
        self.assertEqual(invoices_to_csv([]), "number,issued,customer_id,currency,net,tax,total,due\n")


if __name__ == "__main__":
    unittest.main()
