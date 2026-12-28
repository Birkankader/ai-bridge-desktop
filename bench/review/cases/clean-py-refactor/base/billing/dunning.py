"""Reminders for unpaid invoices."""

from datetime import date


def reminders(invoices, today):
    """The invoices to remind of today, each with the level of its reminder.

    `invoices` are dicts with `number`, `due` (a date), `open_cents` and `disputed`."""
    found = []
    for invoice in invoices:
        if invoice["open_cents"] > 0:
            if not invoice["disputed"]:
                days = (today - invoice["due"]).days
                if days >= 30:
                    found.append((invoice["number"], "final"))
                elif days >= 14:
                    found.append((invoice["number"], "second"))
                elif days >= 3:
                    found.append((invoice["number"], "first"))
    return found


def fee_cents(invoice, today):
    """The late fee: nothing for the first reminder, 5.00 for the second, 15.00 for the last."""
    if invoice["open_cents"] <= 0 or invoice["disputed"]:
        return 0
    days = (today - invoice["due"]).days
    if days >= 30:
        return 1500
    if days >= 14:
        return 500
    return 0


def is_overdue(invoice, today=None):
    today = today or date.today()
    return invoice["open_cents"] > 0 and invoice["due"] < today
