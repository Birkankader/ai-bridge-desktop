"""Currencies the stores trade in, and how their amounts are written in reports.

Amounts are integers in the currency's minor unit: cents for USD, paise for INR, and whole yen
and kronur for JPY and ISK, which have no minor unit. Reports print amounts with the currency's
number of decimals and a comma between thousands; the currency's code is printed once in the
report's header, not next to every number.
"""

from dataclasses import dataclass

from .errors import DataError


@dataclass(frozen=True)
class Currency:
    """An ISO 4217 currency, as much of it as tillbook needs."""

    code: str
    name: str
    minor_units: int

    @property
    def factor(self):
        """Minor units in one major unit: 100 for USD, 1 for JPY."""
        return 10 ** self.minor_units


CURRENCIES = {
    currency.code: currency
    for currency in (
        Currency("USD", "US dollar", 2),
        Currency("JPY", "Japanese yen", 0),
        Currency("INR", "Indian rupee", 2),
        Currency("ISK", "Icelandic krona", 0),
        Currency("EUR", "Euro", 2),
        Currency("GBP", "Pound sterling", 2),
        Currency("SGD", "Singapore dollar", 2),
        Currency("AED", "UAE dirham", 2),
    )
}


def get_currency(code):
    """The Currency of an ISO code; DataError for a currency tillbook does not know."""
    try:
        return CURRENCIES[code]
    except KeyError:
        raise DataError(f"unknown currency {code!r}") from None


def format_amount(amount, code, *, signed=False):
    """`amount` minor units of currency `code` as text: 123456 USD is '1,234.56', 4560 JPY '4,560'.

    A negative amount gets a leading minus ('-31.17'); with signed=True a positive amount gets a
    leading plus. Zero is never signed ('0.00')."""
    currency = get_currency(code)
    if isinstance(amount, bool) or not isinstance(amount, int):
        raise TypeError(f"amounts are ints in minor units, not {type(amount).__name__}")
    sign = ""
    if amount < 0:
        sign = "-"
    elif amount > 0 and signed:
        sign = "+"
    whole, fraction = divmod(abs(amount), currency.factor)
    text = f"{whole:,}"
    if currency.minor_units:
        text += "." + str(fraction).rjust(currency.minor_units, "0")
    return sign + text


def parse_amount(text, code):
    """The inverse of format_amount: '1,234.56' in USD is 123456. For amounts typed by a person."""
    currency = get_currency(code)
    cleaned = text.strip().replace(",", "")
    negative = cleaned.startswith("-")
    cleaned = cleaned.lstrip("+-")
    whole, _, fraction = cleaned.partition(".")
    if not whole.isdigit() or (fraction and not fraction.isdigit()):
        raise DataError(f"not an amount: {text!r}")
    if len(fraction) > currency.minor_units:
        raise DataError(f"{text!r} has more decimals than {code} has")
    value = int(whole) * currency.factor
    if currency.minor_units:
        value += int(fraction.ljust(currency.minor_units, "0"))
    return -value if negative else value
