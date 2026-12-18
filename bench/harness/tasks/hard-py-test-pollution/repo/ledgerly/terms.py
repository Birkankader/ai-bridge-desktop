"""Payment terms: when an invoice is due, and the discount for paying early."""

import datetime
from dataclasses import dataclass
from decimal import Decimal


@dataclass(frozen=True)
class PaymentTerms:
    days: int = 30
    early_days: int = 0
    early_discount: Decimal = Decimal("0")

    def due_date(self, issued):
        return issued + datetime.timedelta(days=self.days)

    def early_until(self, issued):
        """The last day the early payment discount applies, or None when there is none."""
        if not self.early_days or not self.early_discount:
            return None
        return issued + datetime.timedelta(days=self.early_days)

    def amount_due(self, total, issued, paid_on):
        """What settles an invoice of `total` when it is paid on `paid_on`."""
        last = self.early_until(issued)
        if last is not None and paid_on <= last:
            return total - total * self.early_discount
        return total

    def describe(self):
        if self.early_until(datetime.date(2000, 1, 1)) is None:
            return f"Net {self.days} days"
        percent = (self.early_discount * 100).normalize()
        return f"{format(percent, 'f')}% within {self.early_days} days, net {self.days} days"


NET_14 = PaymentTerms(days=14)
NET_30 = PaymentTerms(days=30)
TWO_TEN_NET_30 = PaymentTerms(days=30, early_days=10, early_discount=Decimal("0.02"))
