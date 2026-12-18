"""Currency conversion from a table of rates."""

from decimal import Decimal

from . import currencies, rounding
from .money import Money


class MissingRate(LookupError):
    """Raised when a table has no rate, direct or inverse, for a pair of currencies."""


class RateTable:
    """Exchange rates of one day: 1 unit of `base` buys `rate` units of `quote`."""

    def __init__(self, day, rates=None):
        self.day = day
        self._rates = {}
        self._inverse = {}
        for (base, quote), rate in (rates or {}).items():
            self.set(base, quote, rate)

    def set(self, base, quote, rate):
        rate = Decimal(str(rate))
        if rate <= 0:
            raise ValueError("a rate is positive")
        self._rates[(base, quote)] = rate
        self._inverse.clear()

    def rate(self, base, quote):
        if base == quote:
            return Decimal("1")
        if (base, quote) in self._rates:
            return self._rates[(base, quote)]
        if (quote, base) in self._rates:
            if (base, quote) not in self._inverse:
                self._inverse[(base, quote)] = Decimal("1") / self._rates[(quote, base)]
            return self._inverse[(base, quote)]
        raise MissingRate(f"no rate from {base} to {quote} on {self.day}")

    def convert(self, money, quote):
        """`money` in currency `quote`, rounded half up to the minor unit of `quote`."""
        target = currencies.get(quote)
        exact = money.amount * self.rate(money.currency, target.code)
        return Money(rounding.to_minor(exact, target.minor_units), target.code)
