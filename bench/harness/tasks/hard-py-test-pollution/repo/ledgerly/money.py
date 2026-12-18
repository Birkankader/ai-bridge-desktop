"""Money: an exact amount in one currency, kept as a whole number of minor units."""

from dataclasses import dataclass
from decimal import Decimal

from . import currencies, rounding


class CurrencyMismatch(ValueError):
    """Raised when amounts in different currencies are combined."""


@dataclass(frozen=True)
class Money:
    minor: int
    currency: str

    @classmethod
    def of(cls, amount, currency):
        """Money from an amount in major units: Money.of("12.50", "EUR") is 1250 cents."""
        cur = currencies.get(currency)
        return cls(rounding.to_minor(Decimal(str(amount)), cur.minor_units), cur.code)

    @classmethod
    def zero(cls, currency):
        return cls(0, currencies.get(currency).code)

    @property
    def amount(self):
        """The amount in major units, as a Decimal with the currency's number of decimals."""
        return Decimal(self.minor).scaleb(-currencies.get(self.currency).minor_units)

    def is_zero(self):
        return self.minor == 0

    def _check(self, other):
        if other.currency != self.currency:
            raise CurrencyMismatch(f"cannot combine {self.currency} and {other.currency}")

    def __add__(self, other):
        if isinstance(other, int) and other == 0:
            return self
        if not isinstance(other, Money):
            return NotImplemented
        self._check(other)
        return Money(self.minor + other.minor, self.currency)

    __radd__ = __add__

    def __sub__(self, other):
        if not isinstance(other, Money):
            return NotImplemented
        self._check(other)
        return Money(self.minor - other.minor, self.currency)

    def __neg__(self):
        return Money(-self.minor, self.currency)

    def __mul__(self, factor):
        """Multiply by a number; the result is rounded half up to the minor unit."""
        if isinstance(factor, Money):
            return NotImplemented
        exact = Decimal(self.minor) * Decimal(str(factor))
        return Money(rounding.to_minor(exact, 0), self.currency)

    __rmul__ = __mul__

    def __lt__(self, other):
        self._check(other)
        return self.minor < other.minor

    def __le__(self, other):
        self._check(other)
        return self.minor <= other.minor

    def __gt__(self, other):
        self._check(other)
        return self.minor > other.minor

    def __ge__(self, other):
        self._check(other)
        return self.minor >= other.minor

    def allocate(self, weights):
        """Split into parts proportional to `weights`, the parts adding up exactly.

        Remainders go one minor unit at a time to the parts that lost most to rounding,
        the earlier part first on a tie: Money(100, "EUR").allocate([1, 1, 1]) gives
        34, 33 and 33 cents.
        """
        weights = [Decimal(str(w)) for w in weights]
        total = sum(weights)
        if not weights or total <= 0:
            raise ValueError("weights must be positive")
        exact = [Decimal(self.minor) * w / total for w in weights]
        parts = [int(e) for e in exact]
        left = self.minor - sum(parts)
        order = sorted(range(len(parts)), key=lambda i: (-(exact[i] - parts[i]), i))
        for i in order[:left]:
            parts[i] += 1
        return [Money(p, self.currency) for p in parts]


def total(amounts, currency):
    """The sum of `amounts`, or zero in `currency` when there are none."""
    result = Money.zero(currency)
    for amount in amounts:
        result = result + amount
    return result
