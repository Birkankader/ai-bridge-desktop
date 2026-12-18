"""Refunds of returned items, as the tills record them in refunds.jsonl.

A refund gives back part of one earlier order of the same store. For every returned line it is
the share of that line's total that the returned units are -- line total x returned units / units
sold -- rounded half-up to a whole minor unit, line by line (see money.py). The customer gets
back what they paid for those units, discounts and tax included.

A refund counts on the business day on which it was made at the store, whatever the day of the
order it refunds.
"""

from dataclasses import dataclass

from . import clock
from .errors import DataError
from .money import Ratio
from .payments import METHODS


@dataclass(frozen=True)
class ReturnedItem:
    """`quantity` units of the order's line number `line` (0-based) came back."""

    line: int
    quantity: int

    @classmethod
    def from_dict(cls, data):
        return cls(line=data["line"], quantity=data["qty"])

    def to_dict(self):
        return {"line": self.line, "qty": self.quantity}


@dataclass(frozen=True)
class Refund:
    """A refund. refunded_at is an aware datetime in UTC; payout is what the till paid back."""

    refund_id: str
    order_id: str
    store: str
    refunded_at: object
    items: tuple
    payout: int
    method: str = "cash"

    def __post_init__(self):
        if not self.items:
            raise DataError(f"refund {self.refund_id}: returns nothing")
        if self.method not in METHODS:
            raise DataError(f"refund {self.refund_id}: unknown payout method {self.method!r}")

    @classmethod
    def from_dict(cls, data, *, source=None, line=None):
        try:
            return cls(
                refund_id=data["id"],
                order_id=data["order"],
                store=data["store"],
                refunded_at=clock.parse_instant(data["refunded_at"], source=source, line=line),
                items=tuple(ReturnedItem.from_dict(item) for item in data["items"]),
                payout=data["payout"],
                method=data.get("method", "cash"),
            )
        except KeyError as missing:
            raise DataError(f"refund record without {missing.args[0]!r}", source=source, line=line) from None

    def to_dict(self, zone=clock.UTC):
        return {
            "id": self.refund_id,
            "order": self.order_id,
            "store": self.store,
            "refunded_at": clock.format_instant(self.refunded_at, zone),
            "items": [item.to_dict() for item in self.items],
            "payout": self.payout,
            "method": self.method,
        }


def line_refund(priced_line, quantity):
    """What `quantity` returned units of a priced line give back."""
    if not 0 < quantity <= priced_line.quantity:
        raise DataError(f"cannot return {quantity} of {priced_line.quantity} units of {priced_line.sku}")
    return Ratio(quantity, priced_line.quantity).of(priced_line.total)


def refund_amount(priced_order, refund):
    """What a refund gives back, from the priced order it refunds (pricing.PricedOrder)."""
    if refund.order_id != priced_order.order.order_id:
        raise DataError(f"refund {refund.refund_id} is not for order {priced_order.order.order_id}")
    total = 0
    for item in refund.items:
        if not 0 <= item.line < len(priced_order.lines):
            raise DataError(f"refund {refund.refund_id}: order {refund.order_id} has no line {item.line}")
        total += line_refund(priced_order.lines[item.line], item.quantity)
    return total
