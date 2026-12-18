"""The cash-up at closing: what each tender of a store should hold for a business day, against
what the staff counted.

The expected amount of a method is what the day's completed orders were paid by it, less what
the day's refunds paid out by it (payments.by_method), plus the opening float for cash. The
counted amounts come from the closing sheet. A difference is counted - expected: positive when
the drawer holds more than it should.
"""

from dataclasses import dataclass

from . import payments
from .currency import format_amount, parse_amount
from .errors import DataError


@dataclass(frozen=True)
class CashUpLine:
    """One payment method of a cash-up."""

    method: str
    expected: int
    counted: int | None

    @property
    def difference(self):
        """counted - expected, or None when the method was not counted."""
        if self.counted is None:
            return None
        return self.counted - self.expected


@dataclass(frozen=True)
class CashUp:
    """The cash-up of one store's business day."""

    store: str
    day: object
    currency: str
    float_amount: int
    lines: tuple

    @property
    def total_difference(self):
        """The sum of the differences of the counted methods."""
        return sum(line.difference for line in self.lines if line.difference is not None)

    @property
    def balanced(self):
        """True when every counted method matches."""
        return all(line.difference in (None, 0) for line in self.lines)

    def line(self, method):
        for line in self.lines:
            if line.method == method:
                return line
        raise KeyError(method)


def parse_counts(texts, currency):
    """{'cash': amount, ...} from 'METHOD=AMOUNT' texts as typed on the command line
    ('cash=1,204.50'); amounts in major units of `currency`."""
    counts = {}
    for text in texts:
        method, sep, amount = text.partition("=")
        method = method.strip().lower()
        if not sep or method not in payments.METHODS:
            raise DataError(f"expected METHOD=AMOUNT with a method of {', '.join(payments.METHODS)}: {text!r}")
        if method in counts:
            raise DataError(f"{method} counted twice")
        counts[method] = parse_amount(amount, currency)
    return counts


def cash_up(ledger, store_code, day, counted=None, float_amount=0):
    """The CashUp of a store's business day, with the `counted` amounts by method (minor units)."""
    store = ledger.store(store_code)
    orders = ledger.repository.orders_on(store_code, day)
    refunds = ledger.repository.refunds_on(store_code, day)
    expected = payments.by_method(orders, refunds)
    expected["cash"] += float_amount
    counted = counted or {}
    lines = tuple(CashUpLine(method, expected[method], counted.get(method)) for method in payments.METHODS)
    return CashUp(store=store.code, day=day, currency=store.currency, float_amount=float_amount, lines=lines)


def render_cash_up(cashup):
    """The cash-up as a text table."""
    money = lambda amount, signed=False: format_amount(amount, cashup.currency, signed=signed)  # noqa: E731
    lines = [
        "Cash-up",
        f"Store     {cashup.store}",
        f"Day       {cashup.day.isoformat()}",
        f"Currency  {cashup.currency}",
        f"Float     {money(cashup.float_amount)}",
        "",
        f"{'Method':<10}{'Expected':>14}{'Counted':>14}{'Difference':>14}",
    ]
    for line in cashup.lines:
        counted = "-" if line.counted is None else money(line.counted)
        difference = "-" if line.difference is None else money(line.difference, signed=True)
        lines.append(f"{line.method:<10}{money(line.expected):>14}{counted:>14}{difference:>14}")
    lines += ["", "Balanced" if cashup.balanced else f"Off by {money(cashup.total_difference, signed=True)}"]
    return "\n".join(lines) + "\n"
