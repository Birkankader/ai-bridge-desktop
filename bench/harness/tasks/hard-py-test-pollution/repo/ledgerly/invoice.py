"""Invoices: lines, totals and the tax breakdown."""

from collections import OrderedDict

from .money import CurrencyMismatch, total
from .tax import TaxTable, line_tax
from .terms import NET_30


class Invoice:
    """An invoice to one customer, in the customer's currency."""

    def __init__(self, customer, number, issued, tax_table=None, terms=None, lines=None, notes=None):
        self.customer = customer
        self.number = number
        self.issued = issued
        self.currency = customer.currency
        self.tax_table = tax_table if tax_table is not None else TaxTable()
        self.terms = terms if terms is not None else NET_30
        self.lines = []
        self.notes = list(notes or ())
        for line in lines or ():
            self.add_line(line)

    def __repr__(self):
        return f"Invoice({self.number!r}, {len(self.lines)} lines)"

    def add_line(self, line):
        if line.currency != self.currency:
            raise CurrencyMismatch(f"{line.description!r} is in {line.currency}, the invoice in {self.currency}")
        self.lines.append(line)
        return line

    def subtotal(self):
        """The sum of the lines' net amounts."""
        return total((line.net() for line in self.lines), self.currency)

    def tax_breakdown(self):
        """The tax per rate, highest rate first: an ordered dict from rate to Money.

        Tax is computed per line and rounded there; a rate that only exempt lines
        would have shows up as 0.
        """
        by_rate = {}
        for line in self.lines:
            rate = self.tax_table.rate_for(line.category)
            by_rate[rate] = by_rate.get(rate, 0) + line_tax(line.net(), rate)
        return OrderedDict(sorted(by_rate.items(), key=lambda item: -item[0]))

    def tax_total(self):
        return total(self.tax_breakdown().values(), self.currency)

    def total(self):
        return self.subtotal() + self.tax_total()

    def due_date(self):
        return self.terms.due_date(self.issued)
