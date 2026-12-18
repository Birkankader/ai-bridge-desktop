"""The records the app works with."""

from dataclasses import dataclass
from typing import Optional

from . import names

ORDER_STATUSES = ("open", "paid", "cancelled")


@dataclass(frozen=True)
class Customer:
    id: int
    given_name: str
    family_name: str
    email: Optional[str]
    city: Optional[str]
    created_at: str

    @property
    def display_name(self):
        return names.display_name(self.given_name, self.family_name)

    @classmethod
    def from_row(cls, row):
        return cls(row["id"], row["given_name"], row["family_name"], row["email"], row["city"], row["created_at"])


@dataclass(frozen=True)
class Order:
    id: int
    customer_id: int
    total_cents: int
    placed_at: str
    status: str

    @classmethod
    def from_row(cls, row):
        return cls(row["id"], row["customer_id"], row["total_cents"], row["placed_at"], row["status"])
