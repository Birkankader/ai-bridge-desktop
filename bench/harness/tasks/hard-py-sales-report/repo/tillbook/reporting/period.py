"""The sales of one store over a run of business days: one daily report per day, and their sums."""

from dataclasses import dataclass
from datetime import date

from .. import clock
from .daily import daily_report


@dataclass(frozen=True)
class PeriodReport:
    """Daily reports of `store` from `first_day` to `last_day`, both included, one per day
    (days without orders included, with zeros)."""

    store: str
    store_name: str
    currency: str
    first_day: date
    last_day: date
    days: tuple

    def total(self, name):
        """The sum of a daily figure over the period, e.g. total('sales')."""
        return sum(getattr(day, name) for day in self.days)

    @property
    def orders(self):
        return self.total("orders")

    @property
    def sales(self):
        return self.total("sales")

    @property
    def refunds(self):
        return self.total("refunds")

    @property
    def net_sales(self):
        return self.total("net_sales")

    @property
    def collected(self):
        return self.total("collected")

    @property
    def over_short(self):
        return self.total("over_short")

    def best_day(self):
        """The daily report with the highest net sales (the earliest of equals), or None."""
        best = None
        for day in self.days:
            if best is None or day.net_sales > best.net_sales:
                best = day
        return best

    def days_over_short(self):
        """The daily reports whose over/short is not zero."""
        return [day for day in self.days if day.over_short]


def period_report(ledger, store_code, first_day, last_day):
    """The PeriodReport of a store from first_day to last_day (both included)."""
    if last_day < first_day:
        raise ValueError("the period ends before it starts")
    store = ledger.store(store_code)
    days = tuple(daily_report(ledger, store_code, day) for day in clock.days_between(first_day, last_day))
    return PeriodReport(
        store=store.code,
        store_name=store.name,
        currency=store.currency,
        first_day=first_day,
        last_day=last_day,
        days=days,
    )
