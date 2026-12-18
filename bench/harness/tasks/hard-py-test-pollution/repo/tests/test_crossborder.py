import unittest
from decimal import Decimal

from ledgerly import crossborder
from ledgerly.customers import Customer
from ledgerly.tax import ZeroRatedTable


class CrossBorderTest(unittest.TestCase):
    def test_consumer_in_eu_pays_german_vat(self):
        customer = Customer(1, "Claire Martin", "FR", locale="fr_FR", currency="EUR")
        table = crossborder.tax_table_for(customer)
        self.assertEqual(table.rate_for("services"), Decimal("0.19"))
        self.assertEqual(table.rate_for("books"), Decimal("0.07"))
        self.assertFalse(crossborder.is_reverse_charge(customer))

    def test_domestic_business_pays_german_vat(self):
        customer = Customer(2, "Weber GmbH", "DE", locale="de_DE", currency="EUR", vat_id="DE811907980")
        table = crossborder.tax_table_for(customer)
        self.assertEqual(table.rate_for("services"), Decimal("0.19"))
        self.assertEqual(crossborder.invoice_note(customer), "")

    def test_export_outside_eu_is_zero_rated(self):
        customer = Customer(3, "Lakeside Press", "US", currency="USD", vat_id="EIN 12-3456789")
        table = crossborder.tax_table_for(customer)
        self.assertIsInstance(table, ZeroRatedTable)
        self.assertEqual(table.rate_for("books"), Decimal("0"))
        self.assertEqual(table.rate_for("services"), Decimal("0"))
        self.assertTrue(crossborder.is_export(customer))

    def test_invoice_notes(self):
        business = Customer(4, "Lumière SARL", "FR", locale="fr_FR", currency="EUR", vat_id="FR40303265045")
        swiss = Customer(5, "Bergli AG", "CH", locale="de_CH", currency="CHF", vat_id="CHE-123.456.788")
        self.assertEqual(crossborder.invoice_note(business), crossborder.REVERSE_CHARGE_NOTE)
        self.assertEqual(crossborder.invoice_note(swiss), crossborder.EXPORT_NOTE)

    def test_reverse_charge_for_eu_business(self):
        customer = Customer(6, "Lumière SARL", "FR", locale="fr_FR", currency="EUR", vat_id="FR40303265045")
        table = crossborder.tax_table_for(customer)
        self.assertTrue(crossborder.is_reverse_charge(customer))
        self.assertEqual(table.rate_for("services"), Decimal("0"))
        self.assertEqual(table.rate_for("books"), Decimal("0.07"))
        self.assertEqual(table.rate_for("goods"), Decimal("0.19"))


if __name__ == "__main__":
    unittest.main()
