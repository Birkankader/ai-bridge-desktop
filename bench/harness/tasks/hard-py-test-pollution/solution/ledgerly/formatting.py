"""Money and rates as people read them: symbol, digit grouping and decimal mark of a locale."""

import functools
from collections import namedtuple
from decimal import Decimal

from . import currencies, locales

Pattern = namedtuple("Pattern", "prefix suffix decimal group minor_units")


def format_money(money, locale=None):
    """`money` as text in `locale`, or in the active locale when `locale` is None.

    format_money(Money.of("1234.5", "EUR"), "de_DE") == "1.234,50 €"
    format_money(Money.of("1234.5", "EUR"), "en_IE") == "€1,234.50"
    A negative amount starts with a minus sign: "-$5.00".
    """
    # The cache key must name the locale: None would mean whichever locale was active first.
    pattern = _pattern_for(money.currency, locales.active_locale() if locale is None else locale)
    digits = str(abs(money.minor)).rjust(pattern.minor_units + 1, "0")
    if pattern.minor_units:
        whole, fraction = digits[: -pattern.minor_units], digits[-pattern.minor_units:]
        number = group_digits(whole, pattern.group) + pattern.decimal + fraction
    else:
        number = group_digits(digits, pattern.group)
    sign = "-" if money.minor < 0 else ""
    return f"{sign}{pattern.prefix}{number}{pattern.suffix}"


def group_digits(digits, separator):
    """Digits in groups of three from the right: group_digits("1234567", ",") == "1,234,567"."""
    groups = []
    while len(digits) > 3:
        groups.insert(0, digits[-3:])
        digits = digits[:-3]
    groups.insert(0, digits)
    return separator.join(groups)


@functools.lru_cache(maxsize=128)
def _pattern_for(code, locale):
    """How amounts in currency `code` are written in `locale`.

    Statements format thousands of amounts and every pattern needs two table lookups,
    so a pattern is built once per currency and locale and then reused.
    """
    currency = currencies.get(code)
    conv = locales.conventions(locale)
    # A symbol made of letters (CHF, kr) is always set off by a space.
    space = " " if conv.symbol_space or currency.symbol.isalpha() else ""
    if conv.symbol_first:
        prefix, suffix = currency.symbol + space, ""
    else:
        prefix, suffix = "", space + currency.symbol
    return Pattern(prefix, suffix, conv.decimal, conv.group, currency.minor_units)


def format_percent(rate, locale=None):
    """A rate given as a fraction, as a percentage: Decimal("0.19") is "19%" in en_US, "19 %" in de_DE.

    Up to two decimals are shown, without trailing zeros: Decimal("0.075") is "7.5%".
    """
    conv = locales.conventions(locale)
    percent = (Decimal(rate) * 100).quantize(Decimal("0.01")).normalize()
    text = format(percent, "f")
    if "." in text:
        text = text.replace(".", conv.decimal)
    return text + (" %" if conv.percent_space else "%")
