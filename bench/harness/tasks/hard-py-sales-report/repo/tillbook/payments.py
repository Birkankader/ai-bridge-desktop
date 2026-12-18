"""How customers paid, and what a day's drawer should hold.

Each order records its payments: one or more tenders (cash, card, voucher, mobile) that add up to
what the till charged. Each refund records its payout: what the till gave back. The money a store
collected on a business day is what its orders of that day were paid, less what its refunds of
that day paid out.
"""

from dataclasses import dataclass

from .errors import DataError

METHODS = ("cash", "card", "voucher", "mobile")


@dataclass(frozen=True)
class Payment:
    """One tender of an order: `amount` minor units by `method`."""

    method: str
    amount: int

    def __post_init__(self):
        if self.method not in METHODS:
            raise DataError(f"unknown payment method {self.method!r}")
        if not isinstance(self.amount, int) or self.amount < 0:
            raise DataError(f"payment amount must be a whole number of minor units, not {self.amount!r}")

    @classmethod
    def from_dict(cls, data):
        return cls(method=data["method"], amount=data["amount"])

    def to_dict(self):
        return {"method": self.method, "amount": self.amount}


def collected(orders, refunds=()):
    """What the drawers and terminals took in for these orders, less these refunds' payouts.
    Voided orders took nothing."""
    taken = sum(order.paid for order in orders if order.is_completed)
    paid_out = sum(refund.payout for refund in refunds)
    return taken - paid_out


def by_method(orders, refunds=()):
    """collected() split by payment method: {method: amount}, every method listed."""
    totals = {method: 0 for method in METHODS}
    for order in orders:
        if not order.is_completed:
            continue
        for payment in order.payments:
            totals[payment.method] += payment.amount
    for refund in refunds:
        totals[refund.method] -= refund.payout
    return totals


def cash_expected(orders, refunds=(), float_amount=0):
    """What the cash drawer should hold at closing: the opening float plus cash taken, less cash
    paid out."""
    return float_amount + by_method(orders, refunds)["cash"]
