"""Discounts: volume tiers and the arithmetic of applying a discount."""

from decimal import Decimal

DEFAULT_TIERS = ((100, Decimal("0.10")), (50, Decimal("0.05")), (10, Decimal("0.02")))


def volume_discount(quantity, tiers=DEFAULT_TIERS):
    """The discount fraction for buying `quantity` units: the best tier whose minimum is reached.

    `tiers` is a sequence of (minimum quantity, fraction) pairs in any order.
    """
    best = Decimal("0")
    for minimum, fraction in tiers:
        if quantity >= minimum and fraction > best:
            best = fraction
    return best


def apply_discount(amount, fraction):
    """`amount` (Money) less `fraction` of it, the discount rounded half up to the minor unit."""
    fraction = Decimal(str(fraction))
    if not Decimal("0") <= fraction <= Decimal("1"):
        raise ValueError("a discount is a fraction between 0 and 1")
    return amount - amount * fraction


def combine(*fractions):
    """Discounts applied one after another, as one fraction: combine(0.1, 0.1) == 0.19."""
    remaining = Decimal("1")
    for fraction in fractions:
        remaining *= Decimal("1") - Decimal(str(fraction))
    return Decimal("1") - remaining
