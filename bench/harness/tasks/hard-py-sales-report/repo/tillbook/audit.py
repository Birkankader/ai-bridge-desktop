"""What loss prevention looks at: voided orders, large refunds and late refunds.

Nothing here changes a report; it lists records worth a second look, with the reason.
"""

from dataclasses import dataclass
from datetime import timedelta

from . import clock

# A refund is large when it gives back at least this share of its order's total, in percent.
LARGE_REFUND_PERCENT = 50
# A refund is late when it is made more than this many days after its order.
LATE_REFUND_DAYS = 14


@dataclass(frozen=True)
class AuditEntry:
    """A record worth a second look."""

    store: str
    record: str
    at: object
    reason: str

    def __str__(self):
        return f"{self.store} {self.record} {clock.format_instant(self.at)}: {self.reason}"


def voided_orders(ledger, store_code=None):
    """An entry for every voided order, oldest first."""
    entries = []
    for order in ledger.repository.orders(store_code):
        if not order.is_completed:
            entries.append(AuditEntry(order.store, order.order_id, order.placed_at, "voided at the till"))
    return entries


def suspicious_refunds(ledger, store_code=None):
    """An entry for every large or late refund, oldest first; a refund can be both."""
    entries = []
    for refund in ledger.repository.refunds(store_code):
        priced = ledger.priced_order(refund.order_id)
        amount = ledger.refund_amount(refund)
        if priced.total and amount * 100 >= priced.total * LARGE_REFUND_PERCENT:
            entries.append(
                AuditEntry(refund.store, refund.refund_id, refund.refunded_at,
                           f"gives back {amount} of {priced.total} of order {refund.order_id}")
            )
        if refund.refunded_at - priced.order.placed_at > timedelta(days=LATE_REFUND_DAYS):
            entries.append(
                AuditEntry(refund.store, refund.refund_id, refund.refunded_at,
                           f"made more than {LATE_REFUND_DAYS} days after order {refund.order_id}")
            )
    return entries


def audit(ledger, store_code=None):
    """Every audit entry of a store (or all stores), oldest first."""
    entries = voided_orders(ledger, store_code) + suspicious_refunds(ledger, store_code)
    return sorted(entries, key=lambda entry: (entry.at, entry.record))
