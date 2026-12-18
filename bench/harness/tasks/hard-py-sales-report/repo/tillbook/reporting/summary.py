"""The chain summary of one business day: a row per store, each in its own currency.

There is no conversion between currencies: a chain total in one currency is the finance team's
job, with their exchange rates. Each store's row is its daily report for its own business day
`day` (which starts at a different instant in every time zone).
"""

from dataclasses import dataclass

from ..currency import format_amount
from .daily import daily_report


@dataclass(frozen=True)
class SummaryRow:
    store: str
    store_name: str
    currency: str
    orders: int
    sales: int
    refunds: int
    net_sales: int
    over_short: int


def chain_summary(ledger, day, store_codes=None):
    """A SummaryRow per store (or per store of `store_codes`), sorted by store code."""
    codes = store_codes or ledger.stores.codes()
    rows = []
    for code in sorted(codes):
        report = daily_report(ledger, code, day)
        rows.append(
            SummaryRow(
                store=report.store,
                store_name=report.store_name,
                currency=report.currency,
                orders=report.orders,
                sales=report.sales,
                refunds=report.refunds,
                net_sales=report.net_sales,
                over_short=report.over_short,
            )
        )
    return rows


def stores_off(rows):
    """The rows whose over/short is not zero: the stores to call in the morning."""
    return [row for row in rows if row.over_short]


def render_summary(day, rows):
    """The chain summary as a text table."""
    header = f"{'Store':<8}{'Cur':<5}{'Orders':>7}{'Sales':>14}{'Refunds':>12}{'Net sales':>14}{'Over/short':>12}"
    lines = [f"Chain summary, business day {day.isoformat()}", "", header, "-" * len(header)]
    for row in rows:
        money = lambda amount, signed=False: format_amount(amount, row.currency, signed=signed)  # noqa: E731
        lines.append(
            f"{row.store:<8}{row.currency:<5}{row.orders:>7}{money(row.sales):>14}{money(-row.refunds):>12}"
            f"{money(row.net_sales):>14}{money(row.over_short, signed=True):>12}"
        )
    off = stores_off(rows)
    lines += ["", f"{len(off)} of {len(rows)} stores over or short" if off else "Every store balanced"]
    return "\n".join(lines) + "\n"
