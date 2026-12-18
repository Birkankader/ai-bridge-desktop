"""Member discounts.

A customer who shows a member card gets the rate of their tier off every line of the order that
no promotion applies to. Member discounts never stack with promotions: a line with a promotion
keeps the promotion's discount, even where the member rate would give more.

A line's member discount is the tier's rate of the line's gross amount (unit price x quantity),
rounded half-up to a whole minor unit like every derived amount (see money.py).
"""

from .errors import DataError
from .money import Ratio

TIERS = {
    "silver": Ratio(5, 100),
    "gold": Ratio(10, 100),
    "staff": Ratio(15, 100),
}


def member_rate(tier):
    """The Ratio of a tier, or None for an order without a member card (tier None or '')."""
    if not tier:
        return None
    try:
        return TIERS[tier]
    except KeyError:
        raise DataError(f"unknown member tier {tier!r}") from None


def member_discount(gross, tier):
    """The member discount on a line whose gross amount is `gross`, for a member of `tier`
    (0 without a member card)."""
    rate = member_rate(tier)
    if rate is None:
        return 0
    return rate.of(gross)


def describe(tier):
    """'gold (10%)', or 'none' without a member card."""
    rate = member_rate(tier)
    if rate is None:
        return "none"
    return f"{tier} ({rate.as_percent().normalize():f}%)"
