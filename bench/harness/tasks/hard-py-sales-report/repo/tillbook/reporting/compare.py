"""A business day against the same weekday a week before, for the morning call."""

from dataclasses import dataclass
from datetime import timedelta

from .daily import daily_report


@dataclass(frozen=True)
class Change:
    """One figure on two days: `before` and `after`, and how it changed."""

    name: str
    before: int
    after: int

    @property
    def delta(self):
        return self.after - self.before

    @property
    def percent(self):
        """The change in percent of `before`, to one decimal and rounded half-up, as text
        ('+12.5%', '-3.0%'); 'new' when before is 0 and after is not, '0.0%' when both are 0."""
        if self.before == 0:
            return "new" if self.after else "0.0%"
        tenths = abs(self.delta) * 1000 * 2 + abs(self.before)
        tenths //= abs(self.before) * 2
        sign = "-" if self.delta < 0 else "+"
        return f"{sign}{tenths // 10}.{tenths % 10}%"


FIGURES = ("orders", "items", "sales", "refunds", "net_sales")


def week_on_week(ledger, store_code, day):
    """{figure: Change} for a store's business day against the same weekday a week before."""
    before = daily_report(ledger, store_code, day - timedelta(days=7))
    after = daily_report(ledger, store_code, day)
    return {name: Change(name, getattr(before, name), getattr(after, name)) for name in FIGURES}


def render_changes(changes):
    lines = [f"{'Figure':<12}{'Before':>12}{'After':>12}{'Change':>10}"]
    for change in changes.values():
        lines.append(f"{change.name:<12}{change.before:>12}{change.after:>12}{change.percent:>10}")
    return "\n".join(lines) + "\n"
