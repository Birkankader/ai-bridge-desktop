"""Promotions: discounts a store runs for a while on some of its products.

A promotion belongs to one store and runs from its first to its last business day, both
included; whether it applies to an order is decided by the order's business day at that store,
not by the date in UTC. It covers the products it names by SKU and every product of the
categories it names. There are three kinds:

- percent: `value` percent off the line's gross amount (money.percent_of, rounded half-up);
- amount: `value` minor units off each unit, never more than the unit price;
- multibuy: buy `buy`, pay for `pay`: for every full group of `buy` units on the line,
  `buy - pay` units are free.

A line gets at most one promotion, the one with the largest discount on that line; when two
give the same discount, the one listed first in promotions.json wins. A promotion whose discount
on a line is zero (a multibuy with fewer than `buy` units) does not apply to that line, so the
line can still get a member discount (loyalty.py).
"""

from dataclasses import dataclass, field
from datetime import date

from . import clock
from .errors import DataError
from .money import percent_of, to_decimal

KINDS = ("percent", "amount", "multibuy")


@dataclass(frozen=True)
class Promotion:
    """One promotion of one store; see the module docstring for the kinds."""

    code: str
    store: str
    kind: str
    first_day: date
    last_day: date
    skus: frozenset = field(default_factory=frozenset)
    categories: frozenset = field(default_factory=frozenset)
    value: object = 0
    buy: int = 0
    pay: int = 0

    def __post_init__(self):
        if self.kind not in KINDS:
            raise DataError(f"promotion {self.code}: unknown kind {self.kind!r}")
        if self.last_day < self.first_day:
            raise DataError(f"promotion {self.code}: ends before it starts")
        if not self.skus and not self.categories:
            raise DataError(f"promotion {self.code}: covers no product")
        if self.kind == "percent" and not 0 < to_decimal(self.value) <= 100:
            raise DataError(f"promotion {self.code}: percent out of range: {self.value}")
        if self.kind == "amount" and (not isinstance(self.value, int) or self.value <= 0):
            raise DataError(f"promotion {self.code}: amount must be a positive whole number of minor units")
        if self.kind == "multibuy" and not 0 <= self.pay < self.buy:
            raise DataError(f"promotion {self.code}: a multibuy needs 0 <= pay < buy")

    def covers(self, product):
        """Whether the promotion names this product, by SKU or by category."""
        return product.sku in self.skus or product.category in self.categories

    def active_on(self, day):
        """Whether `day` (a business day of the store) is within the promotion's days."""
        return self.first_day <= day <= self.last_day

    def discount(self, unit_price, quantity):
        """The discount this promotion gives on a line of `quantity` units at `unit_price`."""
        if self.kind == "percent":
            return percent_of(unit_price * quantity, self.value)
        if self.kind == "amount":
            return min(self.value, unit_price) * quantity
        free_units = (quantity // self.buy) * (self.buy - self.pay)
        return free_units * unit_price

    def describe(self):
        """A short text for reports: '20% off', '30 off each', '3 for 2'."""
        if self.kind == "percent":
            return f"{self.value}% off"
        if self.kind == "amount":
            return f"{self.value} off each"
        return f"{self.buy} for {self.pay}"

    @classmethod
    def from_dict(cls, data, *, source=None):
        try:
            kind = data["kind"]
            value = data.get("value", 0)
            if kind == "percent":
                value = to_decimal(str(value))
            return cls(
                code=data["code"],
                store=data["store"],
                kind=kind,
                first_day=clock.parse_day(data["first_day"]),
                last_day=clock.parse_day(data["last_day"]),
                skus=frozenset(data.get("skus", ())),
                categories=frozenset(data.get("categories", ())),
                value=value,
                buy=int(data.get("buy", 0)),
                pay=int(data.get("pay", 0)),
            )
        except KeyError as missing:
            raise DataError(f"promotion record without {missing.args[0]!r}", source=source) from None

    def to_dict(self):
        data = {
            "code": self.code,
            "store": self.store,
            "kind": self.kind,
            "first_day": self.first_day.isoformat(),
            "last_day": self.last_day.isoformat(),
        }
        if self.skus:
            data["skus"] = sorted(self.skus)
        if self.categories:
            data["categories"] = sorted(self.categories)
        if self.kind == "multibuy":
            data["buy"], data["pay"] = self.buy, self.pay
        else:
            data["value"] = str(self.value) if self.kind == "percent" else self.value
        return data


class PromotionBook:
    """Every promotion of an export, per store in the order promotions.json lists them."""

    def __init__(self, promotions=()):
        self._by_store = {}
        self._codes = set()
        for promotion in promotions:
            self.add(promotion)

    def add(self, promotion):
        if promotion.code in self._codes:
            raise DataError(f"promotion {promotion.code!r} is listed twice")
        self._codes.add(promotion.code)
        self._by_store.setdefault(promotion.store, []).append(promotion)

    def for_store(self, store_code):
        """The promotions of a store, in their listed order."""
        return list(self._by_store.get(store_code, ()))

    def candidates(self, store_code, day, product):
        """The promotions of a store that are running on `day` and cover `product`, in order."""
        return [p for p in self._by_store.get(store_code, ()) if p.active_on(day) and p.covers(product)]

    def best(self, store_code, day, product, unit_price, quantity):
        """The promotion that applies to a line, and its discount: (promotion, discount), or
        (None, 0) when none applies. See the module docstring for how the winner is chosen."""
        chosen, best_discount = None, 0
        for promotion in self.candidates(store_code, day, product):
            discount = promotion.discount(unit_price, quantity)
            if discount > best_discount:
                chosen, best_discount = promotion, discount
        return chosen, best_discount

    def __iter__(self):
        for promotions in self._by_store.values():
            yield from promotions

    def __len__(self):
        return sum(len(promotions) for promotions in self._by_store.values())
