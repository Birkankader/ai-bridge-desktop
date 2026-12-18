import unittest
from decimal import Decimal

from ledgerly.rounding import HALF_EVEN, round_to_increment, to_minor


class RoundingTest(unittest.TestCase):
    def test_to_minor(self):
        self.assertEqual(to_minor(Decimal("12.345"), 2), 1235)
        self.assertEqual(to_minor(Decimal("12.345"), 2, HALF_EVEN), 1234)
        self.assertEqual(to_minor(Decimal("-0.005"), 2), -1)
        self.assertEqual(to_minor(Decimal("99.5"), 0), 100)

    def test_cash_rounding(self):
        self.assertEqual(round_to_increment(1233, 5), 1235)
        self.assertEqual(round_to_increment(1232, 5), 1230)
        self.assertEqual(round_to_increment(-1233, 5), -1235)
        self.assertEqual(round_to_increment(1250, 5), 1250)

    def test_increment_must_be_positive(self):
        with self.assertRaises(ValueError):
            round_to_increment(10, 0)


if __name__ == "__main__":
    unittest.main()
