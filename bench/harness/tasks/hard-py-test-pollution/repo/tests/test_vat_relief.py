import unittest
from decimal import Decimal

from ledgerly.customers import Customer
from ledgerly.tax import TaxTable
from ledgerly.vat_relief import apply_charity_relief, relief_note

SHELTER = Customer(70, "Tierheim Lindenhof e.V.", "DE", locale="de_DE", currency="EUR", charity_number="VR 4711")
SHOP = Customer(71, "Lindenhof Apotheke", "DE", locale="de_DE", currency="EUR")


class VatReliefTest(unittest.TestCase):
    def test_books_at_reduced_rate_for_other_customers(self):
        table = apply_charity_relief(TaxTable(), SHOP)
        self.assertEqual(table.rate_for("books"), Decimal("0.07"))
        self.assertFalse(table.is_exempt("medical"))

    def test_charity_pays_no_vat_on_books_and_medical(self):
        table = apply_charity_relief(TaxTable(), SHELTER)
        self.assertEqual(table.rate_for("books"), Decimal("0"))
        self.assertEqual(table.rate_for("medical"), Decimal("0"))

    def test_charity_still_pays_vat_on_goods(self):
        table = apply_charity_relief(TaxTable(), SHELTER)
        self.assertEqual(table.rate_for("goods"), Decimal("0.19"))

    def test_relief_note(self):
        self.assertEqual(relief_note(SHOP), "")
        self.assertEqual(relief_note(SHELTER), "VAT relief for charity no. VR 4711 on: books, medical.")


if __name__ == "__main__":
    unittest.main()
