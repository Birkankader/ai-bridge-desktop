import unittest
from decimal import Decimal

from ledgerly.discounts import apply_discount, combine, volume_discount
from ledgerly.money import Money


class DiscountsTest(unittest.TestCase):
    def test_volume_tiers(self):
        self.assertEqual(volume_discount(9), Decimal("0"))
        self.assertEqual(volume_discount(10), Decimal("0.02"))
        self.assertEqual(volume_discount(75), Decimal("0.05"))
        self.assertEqual(volume_discount(500), Decimal("0.10"))

    def test_custom_tiers_in_any_order(self):
        tiers = [(5, Decimal("0.01")), (1, Decimal("0")), (20, Decimal("0.03"))]
        self.assertEqual(volume_discount(25, tiers), Decimal("0.03"))
        self.assertEqual(volume_discount(6, tiers), Decimal("0.01"))

    def test_apply_rounds_the_discount(self):
        self.assertEqual(apply_discount(Money.of("19.99", "EUR"), "0.15"), Money.of("16.99", "EUR"))
        self.assertEqual(apply_discount(Money.of("10.00", "EUR"), "0"), Money.of("10.00", "EUR"))

    def test_apply_rejects_bad_fractions(self):
        with self.assertRaises(ValueError):
            apply_discount(Money.of("1", "EUR"), "1.5")

    def test_combine(self):
        self.assertEqual(combine("0.1", "0.1"), Decimal("0.19"))
        self.assertEqual(combine(), Decimal("0"))


if __name__ == "__main__":
    unittest.main()
