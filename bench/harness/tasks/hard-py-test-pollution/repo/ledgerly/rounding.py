"""Rounding of decimal amounts to whole minor units."""

from decimal import ROUND_HALF_EVEN, ROUND_HALF_UP, Decimal

HALF_UP = ROUND_HALF_UP
HALF_EVEN = ROUND_HALF_EVEN


def to_minor(value, minor_units, mode=HALF_UP):
    """`value`, a Decimal in major units, as a whole number of minor units.

    to_minor(Decimal("12.345"), 2) == 1235
    to_minor(Decimal("12.345"), 2, HALF_EVEN) == 1234
    """
    quantum = Decimal(1).scaleb(-minor_units)
    return int(Decimal(value).quantize(quantum, rounding=mode).scaleb(minor_units))


def round_to_increment(minor, increment):
    """Round an amount in minor units to the nearest multiple of `increment`, halves away from zero.

    Used for cash payments where the smallest coin is larger than the minor unit,
    such as 5 Rappen in Switzerland: round_to_increment(1233, 5) == 1235.
    """
    if increment <= 0:
        raise ValueError("increment must be positive")
    sign = -1 if minor < 0 else 1
    whole, rest = divmod(abs(minor), increment)
    if rest * 2 >= increment:
        whole += 1
    return sign * whole * increment
