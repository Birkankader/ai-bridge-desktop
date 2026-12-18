"""VAT relief for registered charities.

Charities buy books and medical supplies free of VAT; everything else they buy is taxed
as usual.
"""

RELIEVED_CATEGORIES = ("books", "medical")


def apply_charity_relief(table, customer):
    """Exempt the relieved categories on `table` when `customer` is a registered charity.

    Returns the table, so the call can be chained.
    """
    if customer.is_charity:
        for category in RELIEVED_CATEGORIES:
            table.exempt(category)
    return table


def relief_note(customer):
    """The line an invoice to a charity carries, or "" for other customers."""
    if not customer.is_charity:
        return ""
    return f"VAT relief for charity no. {customer.charity_number} on: {', '.join(RELIEVED_CATEGORIES)}."
