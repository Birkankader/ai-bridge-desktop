import unittest

from ledgerly import currencies


class CurrenciesTest(unittest.TestCase):
    def test_lookup_is_case_insensitive(self):
        self.assertEqual(currencies.get("eur").code, "EUR")
        self.assertEqual(currencies.get("JPY").minor_units, 0)

    def test_unknown(self):
        with self.assertRaises(currencies.UnknownCurrency):
            currencies.get("XYZ")

    def test_factor(self):
        self.assertEqual(currencies.get("USD").factor, 100)
        self.assertEqual(currencies.get("JPY").factor, 1)

    def test_codes_sorted(self):
        self.assertEqual(currencies.codes(), ["CHF", "EUR", "GBP", "JPY", "SEK", "USD"])


if __name__ == "__main__":
    unittest.main()
