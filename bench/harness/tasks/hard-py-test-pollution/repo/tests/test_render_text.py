import datetime
import unittest

from ledgerly import crossborder
from ledgerly.customers import Customer
from ledgerly.invoice import Invoice
from ledgerly.items import LineItem
from ledgerly.money import Money
from ledgerly.render.columns import table
from ledgerly.render.text import render_invoice
from ledgerly.terms import NET_14


class RenderInvoiceTest(unittest.TestCase):
    def test_invoice_for_german_bookshop(self):
        weber = Customer(12, "Buchhandlung Weber", "DE", locale="de_DE", currency="EUR")
        invoice = Invoice(weber, "INV-2026-0005", datetime.date(2026, 2, 16),
                          tax_table=crossborder.tax_table_for(weber), terms=NET_14)
        invoice.add_line(LineItem("Stadtplan Berlin", 25, Money.of("4.95", "EUR"), category="books"))
        invoice.add_line(LineItem("Kartenständer", 1, Money.of("149.00", "EUR")))
        self.assertEqual(render_invoice(invoice), "\n".join([
            "Invoice INV-2026-0005",
            "To: Buchhandlung Weber",
            "Date: 2026-02-16",
            "",
            "Item              Qty  Unit price    Amount",
            "----------------  ---  ----------  --------",
            "Stadtplan Berlin   25      4,95 €  123,75 €",
            "Kartenständer       1    149,00 €  149,00 €",
            "",
            "Subtotal: 272,75 €",
            "VAT 19 %: 28,31 €",
            "VAT 7 %: 8,66 €",
            "Total: 309,72 €",
            "Due: 2026-03-02",
        ]))

    def test_export_invoice_in_pounds(self):
        harbour = Customer(50, "Harbour Books Ltd", "GB", locale="en_GB", currency="GBP", vat_id="GB980780684")
        invoice = Invoice(harbour, "INV-2026-0006", datetime.date(2026, 2, 17),
                          tax_table=crossborder.tax_table_for(harbour), notes=[crossborder.invoice_note(harbour)])
        invoice.add_line(LineItem("Sea chart, framed", 2, Money.of("1250", "GBP"), category="books"))
        lines = render_invoice(invoice).splitlines()
        self.assertEqual(lines[-5:], [
            "Subtotal: £2,500.00",
            "VAT 0%: £0.00",
            "Total: £2,500.00",
            "Due: 2026-03-19",
            "Export outside the EU: no VAT charged.",
        ])


class TableTest(unittest.TestCase):
    def test_alignment(self):
        self.assertEqual(table(["a", "bb"], [("xyz", "1"), ("q", "22")], align="lr"), [
            "a    bb",
            "---  --",
            "xyz   1",
            "q    22",
        ])

    def test_alignment_letters_must_match(self):
        with self.assertRaises(ValueError):
            table(["a"], [], align="lr")


if __name__ == "__main__":
    unittest.main()
