"""Sales by product category, for the buyers.

Category sales are line totals (what customers paid for the lines, discounts and tax as on the
receipt), so the categories of a day add up to its sales.
"""

from ..catalog import CATEGORIES


def sales_by_category(priced_orders, catalog):
    """{category: (units, sales)} for the categories sold, in the order of catalog.CATEGORIES."""
    totals = {}
    for priced in priced_orders:
        for line in priced.lines:
            category = catalog.get(line.sku).category
            units, sales = totals.get(category, (0, 0))
            totals[category] = (units + line.quantity, sales + line.total)
    return {category: totals[category] for category in CATEGORIES if category in totals}


def share(part, whole):
    """`part` as a percentage of `whole`, to one decimal, as text ('12.5%'); '-' when whole is 0."""
    if not whole:
        return "-"
    tenths = (part * 1000 * 2 + whole) // (whole * 2)
    return f"{tenths // 10}.{tenths % 10}%"
