import unittest
from decimal import Decimal

from ledgerly.money import CurrencyMismatch, Money, total


class MoneyTest(unittest.TestCase):
    def test_of_and_amount(self):
        self.assertEqual(Money.of("12.5", "eur"), Money(1250, "EUR"))
        self.assertEqual(Money.of("12.345", "EUR").minor, 1235)
        self.assertEqual(Money(1250, "EUR").amount, Decimal("12.50"))
        self.assertEqual(Money.of("500", "JPY").amount, Decimal("500"))

    def test_arithmetic(self):
        a, b = Money.of("10.10", "EUR"), Money.of("0.95", "EUR")
        self.assertEqual(a + b, Money.of("11.05", "EUR"))
        self.assertEqual(a - b, Money.of("9.15", "EUR"))
        self.assertEqual(-b, Money.of("-0.95", "EUR"))
        self.assertEqual(sum([a, b]), Money.of("11.05", "EUR"))

    def test_multiply_rounds_half_up(self):
        self.assertEqual(Money.of("0.25", "EUR") * Decimal("0.1"), Money.of("0.03", "EUR"))
        self.assertEqual(Money.of("2.50", "EUR") * 3, Money.of("7.50", "EUR"))

    def test_mixing_currencies(self):
        with self.assertRaises(CurrencyMismatch):
            Money.of("1", "EUR") + Money.of("1", "USD")
        with self.assertRaises(CurrencyMismatch):
            Money.of("1", "EUR") < Money.of("1", "USD")

    def test_allocate(self):
        parts = Money(100, "EUR").allocate([1, 1, 1])
        self.assertEqual([p.minor for p in parts], [34, 33, 33])
        parts = Money(1000, "EUR").allocate([3, 7])
        self.assertEqual([p.minor for p in parts], [300, 700])
        with self.assertRaises(ValueError):
            Money(1, "EUR").allocate([])

    def test_total(self):
        self.assertEqual(total([], "GBP"), Money.zero("GBP"))
        self.assertEqual(total([Money(1, "GBP"), Money(2, "GBP")], "GBP"), Money(3, "GBP"))


if __name__ == "__main__":
    unittest.main()
