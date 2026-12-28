"""Reminders for unpaid invoices."""

from datetime import date

# From how many days after the due date each level applies, the highest first, and its late fee.
LEVELS = (
    (30, "final", 1500),
    (14, "second", 500),
    (3, "first", 0),
)


def _level(invoice, today):
    """The level and fee an invoice has reached, or None when it needs no reminder."""
    if invoice["open_cents"] <= 0 or invoice["disputed"]:
        return None
    days = (today - invoice["due"]).days
    for from_days, name, fee in LEVELS:
        if days >= from_days:
            return name, fee
    return None


def reminders(invoices, today):
    """The invoices to remind of today, each with the level of its reminder.

    `invoices` are dicts with `number`, `due` (a date), `open_cents` and `disputed`."""
    reached = ((invoice["number"], _level(invoice, today)) for invoice in invoices)
    return [(number, level[0]) for number, level in reached if level]


def fee_cents(invoice, today):
    """The late fee: nothing for the first reminder, 5.00 for the second, 15.00 for the last."""
    level = _level(invoice, today)
    return level[1] if level else 0


def is_overdue(invoice, today=None):
    today = today or date.today()
    return invoice["open_cents"] > 0 and invoice["due"] < today
