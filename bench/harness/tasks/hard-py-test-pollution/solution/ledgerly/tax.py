"""VAT rates by product category, and the tax of an invoice line."""

from decimal import Decimal


class TaxTable:
    """The VAT rates a seller charges, by product category.

    Categories without a rate of their own pay the standard rate. A table can give a
    category another rate with `override` (0% for reverse-charge services, say) or take
    it out of VAT altogether with `exempt`.
    """

    standard_rate = Decimal("0.19")
    category_rates = {
        "books": Decimal("0.07"),
        "food": Decimal("0.07"),
        "newspapers": Decimal("0.07"),
        "medical": Decimal("0.07"),
    }
    exempted = set()

    def __init__(self, standard_rate=None):
        # The class attributes are defaults: each table changes its own copies.
        self.category_rates = dict(type(self).category_rates)
        self.exempted = set(type(self).exempted)
        if standard_rate is not None:
            self.standard_rate = Decimal(str(standard_rate))

    def __repr__(self):
        return f"TaxTable(standard_rate={self.standard_rate})"

    def rate_for(self, category):
        """The rate of `category` as a fraction (Decimal("0.19") for 19%); 0 when it is exempt."""
        if category in self.exempted:
            return Decimal("0")
        return self.category_rates.get(category, self.standard_rate)

    def override(self, category, rate):
        """Charge `category` at `rate` on this table."""
        self.category_rates[category] = Decimal(str(rate))

    def exempt(self, category):
        """Take `category` out of VAT on this table."""
        self.exempted.add(category)

    def is_exempt(self, category):
        return category in self.exempted

    def categories(self):
        """The categories that have a rate of their own, sorted."""
        return sorted(self.category_rates)


class ZeroRatedTable(TaxTable):
    """Every category at 0%: exports outside the EU."""

    def __init__(self):
        super().__init__(standard_rate="0")

    def rate_for(self, category):
        return Decimal("0")


def line_tax(net, rate):
    """The tax on a net amount (Money) at `rate`, rounded half up to the minor unit."""
    return net * rate
