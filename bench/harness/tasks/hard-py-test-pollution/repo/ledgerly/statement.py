"""Account statements: what a customer was invoiced, what they paid and what is still due."""

from dataclasses import dataclass
import datetime

from .money import CurrencyMismatch, Money, total


@dataclass(frozen=True)
class Entry:
    day: datetime.date
    reference: str
    description: str
    amount: Money


class Statement:
    """The invoices and payments of one customer, in the customer's currency."""

    columns = ("Date", "Reference", "Description", "Amount")

    def __init__(self, customer, invoices=(), payments=()):
        self.customer = customer
        self.invoices = list(invoices)
        self.payments = list(payments)
        for item in self.invoices:
            if item.currency != customer.currency:
                raise CurrencyMismatch(f"invoice {item.number} is in {item.currency}")
        for payment in self.payments:
            if payment.amount.currency != customer.currency:
                raise CurrencyMismatch(f"payment {payment.reference!r} is in {payment.amount.currency}")

    def entries(self):
        """Invoices (positive) and payments (negative), by date; invoices first on the same day."""
        out = [Entry(inv.issued, inv.number, f"Invoice due {inv.due_date().isoformat()}", inv.total())
               for inv in self.invoices]
        out += [Entry(p.received, p.reference or "payment", "Payment received", -p.amount)
                for p in self.payments]
        return sorted(out, key=lambda e: (e.day, e.amount.minor < 0, e.reference))

    def balance(self):
        """What the customer still owes; negative when they paid more than they were invoiced."""
        return total((entry.amount for entry in self.entries()), self.customer.currency)

    def overdue(self, today):
        """The total of invoices past their due date on `today`, less everything paid, never below zero."""
        late = total((inv.total() for inv in self.invoices if inv.due_date() < today), self.customer.currency)
        paid = total((p.amount for p in self.payments), self.customer.currency)
        rest = late - paid
        return rest if rest.minor > 0 else Money.zero(self.customer.currency)
