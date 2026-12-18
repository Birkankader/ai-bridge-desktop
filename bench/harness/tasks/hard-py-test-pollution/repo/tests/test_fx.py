import datetime
import unittest
from decimal import Decimal

from ledgerly.fx import MissingRate, RateTable
from ledgerly.money import Money

DAY = datetime.date(2026, 5, 4)


class RateTableTest(unittest.TestCase):
    def test_direct_and_inverse(self):
        table = RateTable(DAY, {("EUR", "USD"): "1.0850"})
        self.assertEqual(table.convert(Money.of("100", "EUR"), "USD"), Money.of("108.50", "USD"))
        self.assertEqual(table.convert(Money.of("108.50", "USD"), "EUR"), Money.of("100.00", "EUR"))

    def test_to_currency_without_decimals(self):
        table = RateTable(DAY, {("EUR", "JPY"): "162.37"})
        self.assertEqual(table.convert(Money.of("10.01", "EUR"), "JPY"), Money.of("1625", "JPY"))

    def test_same_currency(self):
        table = RateTable(DAY)
        self.assertEqual(table.rate("GBP", "GBP"), Decimal("1"))

    def test_missing(self):
        with self.assertRaises(MissingRate):
            RateTable(DAY).convert(Money.of("1", "EUR"), "SEK")

    def test_setting_a_rate_replaces_the_inverse(self):
        table = RateTable(DAY, {("EUR", "GBP"): "0.85"})
        table.convert(Money.of("1", "GBP"), "EUR")
        table.set("EUR", "GBP", "0.80")
        self.assertEqual(table.convert(Money.of("8", "GBP"), "EUR"), Money.of("10", "EUR"))

    def test_rates_are_positive(self):
        with self.assertRaises(ValueError):
            RateTable(DAY, {("EUR", "USD"): "0"})


if __name__ == "__main__":
    unittest.main()
