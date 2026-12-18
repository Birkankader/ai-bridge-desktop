import unittest
from decimal import Decimal

from tillbook.currency import format_amount, parse_amount
from tillbook.errors import DataError
from tillbook.money import Ratio, percent_of, round_half_up, split_evenly, sum_amounts


class RoundingTest(unittest.TestCase):
    def test_round_half_up(self):
        self.assertEqual(round_half_up(Decimal("2.5")), 3)
        self.assertEqual(round_half_up(Decimal("3.5")), 4)
        self.assertEqual(round_half_up(Decimal("2.4999")), 2)
        self.assertEqual(round_half_up(Decimal("-2.5")), -3)
        self.assertEqual(round_half_up(7), 7)

    def test_floats_are_refused(self):
        with self.assertRaises(TypeError):
            round_half_up(2.5)

    def test_percent_of(self):
        self.assertEqual(percent_of(1250, 5), 63)
        self.assertEqual(percent_of(1000, "12.5"), 125)
        self.assertEqual(percent_of(999, 10), 100)
        self.assertEqual(percent_of(0, 20), 0)


class RatioTest(unittest.TestCase):
    def test_percent(self):
        self.assertEqual(Ratio.percent("12.5"), Ratio(1, 8))
        self.assertEqual(Ratio.percent(5), Ratio(1, 20))

    def test_of(self):
        self.assertEqual(Ratio(1, 3).of(1000), 333)
        self.assertEqual(Ratio(2, 3).of(1000), 667)
        self.assertEqual(Ratio(1, 8).of(800), 100)
        self.assertEqual(Ratio(5, 100).of(2000), 100)
        self.assertEqual(Ratio(3, 3).of(1234), 1234)

    def test_invalid(self):
        with self.assertRaises(ValueError):
            Ratio(1, 0)
        with self.assertRaises(ValueError):
            Ratio(-1, 2)


class AmountsTest(unittest.TestCase):
    def test_split_evenly(self):
        self.assertEqual(split_evenly(100, 3), [34, 33, 33])
        self.assertEqual(sum(split_evenly(1001, 7)), 1001)

    def test_sum_amounts(self):
        self.assertEqual(sum_amounts([1, 2, 3]), 6)
        with self.assertRaises(TypeError):
            sum_amounts([1, Decimal("2")])

    def test_format_amount(self):
        self.assertEqual(format_amount(123456, "USD"), "1,234.56")
        self.assertEqual(format_amount(-3117, "USD"), "-31.17")
        self.assertEqual(format_amount(5, "USD"), "0.05")
        self.assertEqual(format_amount(4560, "JPY"), "4,560")
        self.assertEqual(format_amount(3, "INR", signed=True), "+0.03")
        self.assertEqual(format_amount(0, "ISK", signed=True), "0")

    def test_parse_amount(self):
        self.assertEqual(parse_amount("1,234.56", "USD"), 123456)
        self.assertEqual(parse_amount("1,234.5", "USD"), 123450)
        self.assertEqual(parse_amount("48,210", "ISK"), 48210)
        self.assertEqual(parse_amount("-0.05", "USD"), -5)
        with self.assertRaises(DataError):
            parse_amount("12.345", "USD")
        with self.assertRaises(DataError):
            parse_amount("1.5", "JPY")


if __name__ == "__main__":
    unittest.main()
