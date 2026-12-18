import unittest
from decimal import Decimal

from ledgerly.money import Money
from ledgerly.tax import TaxTable, ZeroRatedTable, line_tax


class TaxTableTest(unittest.TestCase):
    def test_books_and_food_at_reduced_rate(self):
        table = TaxTable()
        self.assertEqual(table.rate_for("books"), Decimal("0.07"))
        self.assertEqual(table.rate_for("food"), Decimal("0.07"))
        self.assertEqual(table.rate_for("newspapers"), Decimal("0.07"))

    def test_category_override_applies_to_that_table(self):
        table = TaxTable()
        table.override("food", "0.05")
        self.assertEqual(table.rate_for("food"), Decimal("0.05"))
        self.assertEqual(table.rate_for("books"), Decimal("0.07"))

    def test_exempt_category(self):
        table = TaxTable()
        table.exempt("newspapers")
        self.assertTrue(table.is_exempt("newspapers"))
        self.assertEqual(table.rate_for("newspapers"), Decimal("0"))

    def test_line_tax_rounds_half_up(self):
        self.assertEqual(line_tax(Money.of("10.50", "EUR"), Decimal("0.07")), Money.of("0.74", "EUR"))
        self.assertEqual(line_tax(Money.of("0.50", "EUR"), Decimal("0.19")), Money.of("0.10", "EUR"))

    def test_standard_rate_for_other_categories(self):
        self.assertEqual(TaxTable().rate_for("hardware"), Decimal("0.19"))
        reduced_standard = TaxTable(standard_rate="0.16")
        self.assertEqual(reduced_standard.rate_for("hardware"), Decimal("0.16"))
        self.assertEqual(reduced_standard.rate_for("books"), Decimal("0.07"))

    def test_zero_rated_table(self):
        table = ZeroRatedTable()
        self.assertEqual(table.rate_for("books"), Decimal("0"))
        self.assertEqual(table.rate_for("hardware"), Decimal("0"))


if __name__ == "__main__":
    unittest.main()
