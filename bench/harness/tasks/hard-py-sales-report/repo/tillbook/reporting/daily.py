"""The daily sales report of one store: what its tills sold, refunded and collected on one
business day.

The report is what a store manager reconciles the drawers against at closing, so every number in
it follows the README ("Reports"):

- orders, items: the completed orders of the business day, and the units on them;
- gross, discounts, tax, sales: the sums of those orders' priced amounts (pricing.py); sales is
  what customers were charged;
- refunds: the refunds made at the store that business day, whatever day their orders were;
- net sales = sales - refunds;
- collected: what those orders were paid, less what those refunds paid out (payments.py);
- over/short = collected - net sales; zero when the tills charged and refunded what the
  rules say.
"""

from dataclasses import dataclass, field
from datetime import date
from decimal import Decimal

from .. import payments
from ..money import round_half_up
from . import categories, hourly


@dataclass(frozen=True)
class DailyReport:
    """One store's business day; amounts in minor units of `currency`."""

    store: str
    store_name: str
    day: date
    zone_name: str
    currency: str
    prices_include_tax: bool
    orders: int
    items: int
    gross: int
    discounts: int
    tax: int
    sales: int
    refund_count: int
    refunds: int
    collected: int
    by_hour: dict = field(default_factory=dict)
    by_category: dict = field(default_factory=dict)

    @property
    def net_sales(self):
        """Sales less refunds."""
        return self.sales - self.refunds

    @property
    def over_short(self):
        """Collected less net sales: positive when the store took in more than it sold."""
        return self.collected - self.net_sales

    @property
    def average_order(self):
        """Sales per order, rounded half-up; 0 on a day without orders."""
        if not self.orders:
            return 0
        return round_half_up(Decimal(self.sales) / self.orders)

    def to_dict(self):
        """The report as plain values, for JSON and CSV."""
        return {
            "store": self.store,
            "day": self.day.isoformat(),
            "currency": self.currency,
            "orders": self.orders,
            "items": self.items,
            "gross": self.gross,
            "discounts": self.discounts,
            "tax": self.tax,
            "sales": self.sales,
            "refund_count": self.refund_count,
            "refunds": self.refunds,
            "net_sales": self.net_sales,
            "collected": self.collected,
            "over_short": self.over_short,
        }


def daily_report(ledger, store_code, day):
    """The DailyReport of a store's business day `day`."""
    store = ledger.store(store_code)
    priced = ledger.priced_orders_on(store_code, day)
    refunds = ledger.refunds_on(store_code, day)
    return DailyReport(
        store=store.code,
        store_name=store.name,
        day=day,
        zone_name=store.zone_name,
        currency=store.currency,
        prices_include_tax=store.prices_include_tax,
        orders=len(priced),
        items=sum(p.order.item_count for p in priced),
        gross=sum(p.gross for p in priced),
        discounts=sum(p.discount for p in priced),
        tax=sum(p.tax for p in priced),
        sales=sum(p.total for p in priced),
        refund_count=len(refunds),
        refunds=sum(amount for _, amount in refunds),
        collected=payments.collected([p.order for p in priced], [refund for refund, _ in refunds]),
        by_hour=hourly.sales_by_hour(priced, store.zone),
        by_category=categories.sales_by_category(priced, ledger.catalog),
    )
