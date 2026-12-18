"""Invoice lines."""

from dataclasses import dataclass
from decimal import Decimal

from .discounts import apply_discount
from .money import Money


@dataclass(frozen=True)
class LineItem:
    """One line of an invoice: `quantity` units at `unit_price`, less `discount` (a fraction)."""

    description: str
    quantity: Decimal
    unit_price: Money
    category: str = "goods"
    discount: Decimal = Decimal("0")

    def __post_init__(self):
        object.__setattr__(self, "quantity", Decimal(str(self.quantity)))
        object.__setattr__(self, "discount", Decimal(str(self.discount)))
        if self.quantity <= 0:
            raise ValueError("quantity must be positive")

    @property
    def currency(self):
        return self.unit_price.currency

    def gross(self):
        """Quantity times unit price, before the discount."""
        return self.unit_price * self.quantity

    def net(self):
        """The amount of the line after its discount, before tax."""
        return apply_discount(self.gross(), self.discount)
