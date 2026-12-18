"""The currencies ledgerly knows: ISO code, symbol and number of minor units."""

from dataclasses import dataclass


@dataclass(frozen=True)
class Currency:
    code: str
    symbol: str
    minor_units: int
    name: str

    @property
    def factor(self):
        """How many minor units make one major unit (100 for cents, 1 for yen)."""
        return 10 ** self.minor_units


_CURRENCIES = {
    currency.code: currency
    for currency in (
        Currency("USD", "$", 2, "US dollar"),
        Currency("EUR", "€", 2, "Euro"),
        Currency("GBP", "£", 2, "Pound sterling"),
        Currency("JPY", "¥", 0, "Japanese yen"),
        Currency("CHF", "CHF", 2, "Swiss franc"),
        Currency("SEK", "kr", 2, "Swedish krona"),
    )
}


class UnknownCurrency(KeyError):
    """Raised for a currency code ledgerly does not know."""


def get(code):
    """The currency with ISO code `code` (case-insensitive)."""
    try:
        return _CURRENCIES[code.upper()]
    except KeyError:
        raise UnknownCurrency(code) from None


def codes():
    """Every known currency code, sorted."""
    return sorted(_CURRENCIES)
