"""Payments, and how a payment is allocated to a customer's open invoices."""

import datetime
from dataclasses import dataclass

from .money import Money


@dataclass(frozen=True)
class Payment:
    received: datetime.date
    amount: Money
    reference: str = ""


def allocate(payment, invoices, already_paid=None):
    """Spread `payment` over `invoices`, oldest due date first.

    `already_paid` maps an invoice number to what was paid on it before. Returns a dict
    from invoice number to the part of this payment that goes to it, and the part that
    is left over (a credit), as a pair.
    """
    already_paid = dict(already_paid or {})
    left = payment.amount
    out = {}
    for invoice in sorted(invoices, key=lambda inv: (inv.due_date(), inv.number)):
        if left.is_zero():
            break
        open_amount = invoice.total() - already_paid.get(invoice.number, Money.zero(invoice.currency))
        if open_amount.minor <= 0:
            continue
        part = open_amount if open_amount <= left else left
        out[invoice.number] = part
        left = left - part
    return out, left
