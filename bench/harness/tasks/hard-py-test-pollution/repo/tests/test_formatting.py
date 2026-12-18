import unittest
from decimal import Decimal

from ledgerly.formatting import format_money, format_percent, group_digits
from ledgerly.locales import use_locale
from ledgerly.money import Money


class FormatMoneyTest(unittest.TestCase):
    def test_active_locale_is_used(self):
        with use_locale("de_DE"):
            self.assertEqual(format_money(Money.of("1234.5", "EUR")), "1.234,50 €")

    def test_dollars_in_default_locale(self):
        self.assertEqual(format_money(Money.of("1234.5", "USD")), "$1,234.50")
        self.assertEqual(format_money(Money.of("-5", "USD")), "-$5.00")
        self.assertEqual(format_money(Money.of("0.05", "USD")), "$0.05")
        self.assertEqual(format_money(Money.zero("USD")), "$0.00")

    def test_explicit_locale(self):
        self.assertEqual(format_money(Money.of("1234.5", "EUR"), "fr_FR"), "1 234,50 €")
        self.assertEqual(format_money(Money.of("1234.5", "EUR"), "en_IE"), "€1,234.50")
        self.assertEqual(format_money(Money.of("1234.5", "SEK"), "sv_SE"), "1 234,50 kr")
        self.assertEqual(format_money(Money.of("1234.5", "CHF"), "de_CH"), "CHF 1'234.50")

    def test_letter_symbols_get_a_space(self):
        self.assertEqual(format_money(Money.of("99.95", "CHF"), "en_US"), "CHF 99.95")

    def test_yen_has_no_decimals(self):
        self.assertEqual(format_money(Money.of("1234567", "JPY")), "¥1,234,567")


class FormatPercentTest(unittest.TestCase):
    def test_percent(self):
        self.assertEqual(format_percent(Decimal("0.19")), "19%")
        self.assertEqual(format_percent(Decimal("0.19"), "de_DE"), "19 %")
        self.assertEqual(format_percent(Decimal("0.075")), "7.5%")
        self.assertEqual(format_percent(Decimal("0.075"), "de_DE"), "7,5 %")
        self.assertEqual(format_percent(Decimal("0.2")), "20%")
        self.assertEqual(format_percent(Decimal("0")), "0%")


class GroupDigitsTest(unittest.TestCase):
    def test_group_digits(self):
        self.assertEqual(group_digits("1234567", ","), "1,234,567")
        self.assertEqual(group_digits("123", ","), "123")
        self.assertEqual(group_digits("1000", "."), "1.000")


if __name__ == "__main__":
    unittest.main()
