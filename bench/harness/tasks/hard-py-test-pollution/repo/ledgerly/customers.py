"""Customer records."""

from dataclasses import dataclass
from typing import Optional


@dataclass(frozen=True)
class Customer:
    id: int
    name: str
    country: str
    locale: str = "en_US"
    currency: str = "USD"
    vat_id: Optional[str] = None
    charity_number: Optional[str] = None
    email: Optional[str] = None

    @property
    def is_business(self):
        """A customer with a VAT id buys as a business."""
        return bool(self.vat_id)

    @property
    def is_charity(self):
        return bool(self.charity_number)


def by_id(customers):
    """A dict from id to customer; ids must be unique."""
    out = {}
    for customer in customers:
        if customer.id in out:
            raise ValueError(f"duplicate customer id {customer.id}")
        out[customer.id] = customer
    return out
