"""Amounts of money, and the one rounding rule of tillbook.

An amount is an int in the minor unit of its currency (see currency.py); tillbook never keeps
money in a float. Amounts derived from other amounts -- a percentage discount, the tax in a
price, the refunded share of a line -- are worked out exactly with Decimal and then rounded to a
whole minor unit **half-up**: a half goes away from zero, so 62.5 becomes 63 and -62.5 becomes
-63. The tills round the same way, and a report only agrees with the receipts and the cash
drawers when every derived amount here is rounded like that. round_half_up is the rule;
percent_of and Ratio apply it.

Rounding happens where an amount is derived, line by line, never on a sum: an order's tax is the
sum of its lines' rounded taxes.
"""

from dataclasses import dataclass
from decimal import ROUND_HALF_UP, Decimal
from fractions import Fraction

_WHOLE = Decimal(1)


def to_decimal(value):
    """`value` (an int, a Decimal or a numeric string) as a Decimal.

    Floats are refused: 0.1 has no exact binary value, and an amount that is off by a billionth
    can round the other way."""
    if isinstance(value, Decimal):
        return value
    if isinstance(value, (bool, float)):
        raise TypeError(f"use an int, a Decimal or a string, not {type(value).__name__}")
    if isinstance(value, (int, str)):
        return Decimal(value)
    raise TypeError(f"cannot use {type(value).__name__} as an amount")


def round_half_up(value):
    """`value` rounded to a whole number, halves away from zero: 2.5 -> 3, 2.4999 -> 2, -2.5 -> -3."""
    return int(to_decimal(value).quantize(_WHOLE, rounding=ROUND_HALF_UP))


def percent_of(amount, percent):
    """`percent` percent of `amount` minor units, rounded half-up: percent_of(1250, 5) == 63."""
    return round_half_up(Decimal(amount) * to_decimal(percent) / 100)


def sum_amounts(amounts):
    """The sum of some amounts; refuses anything that is not an int, so a stray Decimal or float
    cannot slip into a total."""
    total = 0
    for amount in amounts:
        if isinstance(amount, bool) or not isinstance(amount, int):
            raise TypeError(f"amounts are ints in minor units, not {type(amount).__name__}")
        total += amount
    return total


@dataclass(frozen=True)
class Ratio:
    """An exact fraction numerator/denominator, used for shares of an amount: a member's rate
    (Ratio(5, 100) is 5 %) or the returned part of a line (Ratio(1, 3) when one of three units
    comes back)."""

    numerator: int
    denominator: int

    def __post_init__(self):
        if self.denominator <= 0:
            raise ValueError("a ratio needs a positive denominator")
        if self.numerator < 0:
            raise ValueError("a ratio cannot be negative")

    @classmethod
    def percent(cls, value):
        """The ratio of a percentage, given as an int, a Decimal or a string:
        Ratio.percent("12.5") == Ratio(1, 8)."""
        fraction = Fraction(to_decimal(value)) / 100
        return cls(fraction.numerator, fraction.denominator)

    def of(self, amount):
        """This share of `amount` minor units, as a whole number of minor units."""
        exact = Decimal(amount) * self.numerator / self.denominator
        return int(exact.to_integral_value())

    def as_percent(self):
        """The ratio as a percentage, for printing: Ratio(1, 8).as_percent() == Decimal('12.5')."""
        return Decimal(self.numerator) * 100 / Decimal(self.denominator)

    def __str__(self):
        return f"{self.numerator}/{self.denominator}"


def split_evenly(amount, parts):
    """`amount` split into `parts` whole amounts that differ by at most one minor unit and add up
    to `amount`; the larger shares come first. split_evenly(100, 3) == [34, 33, 33]."""
    if parts <= 0:
        raise ValueError("cannot split into no parts")
    share, rest = divmod(amount, parts)
    return [share + 1] * rest + [share] * (parts - rest)
