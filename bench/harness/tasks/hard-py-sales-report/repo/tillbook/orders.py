"""Orders, as the tills record them in orders.jsonl.

An order holds what the till knew: which store, when, the lines (SKU, quantity and the unit price
charged), the member tier of the customer's card if one was shown, and how the customer paid.
What the order costs is not stored; pricing.py works it out from these facts.

A voided order was cancelled at the till before payment. It stays in the export for the audit
trail, but it is not a sale: reports leave it out.
"""

from dataclasses import dataclass

from . import clock
from .errors import DataError
from .payments import Payment

STATUSES = ("completed", "voided")


@dataclass(frozen=True)
class OrderLine:
    """One line of an order: `quantity` units of `sku` at `unit_price` minor units each."""

    sku: str
    quantity: int
    unit_price: int

    def __post_init__(self):
        if not isinstance(self.quantity, int) or self.quantity <= 0:
            raise DataError(f"line of {self.sku}: quantity must be a positive whole number")
        if not isinstance(self.unit_price, int) or self.unit_price < 0:
            raise DataError(f"line of {self.sku}: unit price must be a whole number of minor units")

    @property
    def gross(self):
        """Unit price x quantity, before any discount."""
        return self.unit_price * self.quantity

    @classmethod
    def from_dict(cls, data):
        return cls(sku=data["sku"], quantity=data["qty"], unit_price=data["unit_price"])

    def to_dict(self):
        return {"sku": self.sku, "qty": self.quantity, "unit_price": self.unit_price}


@dataclass(frozen=True)
class Order:
    """An order. placed_at is an aware datetime in UTC (see clock.py)."""

    order_id: str
    store: str
    placed_at: object
    lines: tuple
    payments: tuple = ()
    member_tier: str | None = None
    status: str = "completed"

    def __post_init__(self):
        if self.status not in STATUSES:
            raise DataError(f"order {self.order_id}: unknown status {self.status!r}")
        if not self.lines:
            raise DataError(f"order {self.order_id}: has no lines")
        if self.placed_at.tzinfo is None:
            raise DataError(f"order {self.order_id}: placed_at must be an aware datetime")

    @property
    def is_completed(self):
        return self.status == "completed"

    @property
    def item_count(self):
        """The number of units on the order."""
        return sum(line.quantity for line in self.lines)

    @property
    def paid(self):
        """What the customer paid, in minor units: the sum of the payments."""
        return sum(payment.amount for payment in self.payments)

    @classmethod
    def from_dict(cls, data, *, source=None, line=None):
        """An order from its record in orders.jsonl."""
        try:
            return cls(
                order_id=data["id"],
                store=data["store"],
                placed_at=clock.parse_instant(data["placed_at"], source=source, line=line),
                lines=tuple(OrderLine.from_dict(item) for item in data["lines"]),
                payments=tuple(Payment.from_dict(item) for item in data.get("payments", ())),
                member_tier=data.get("member") or None,
                status=data.get("status", "completed"),
            )
        except KeyError as missing:
            raise DataError(f"order record without {missing.args[0]!r}", source=source, line=line) from None
        except DataError as error:
            if error.source:
                raise
            raise DataError(str(error), source=source, line=line) from None

    def to_dict(self, zone=clock.UTC):
        """The order's record for orders.jsonl, its time written with the offset of `zone`."""
        data = {
            "id": self.order_id,
            "store": self.store,
            "placed_at": clock.format_instant(self.placed_at, zone),
            "status": self.status,
            "lines": [line.to_dict() for line in self.lines],
            "payments": [payment.to_dict() for payment in self.payments],
        }
        if self.member_tier:
            data["member"] = self.member_tier
        return data
