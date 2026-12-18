"""Tax rates, and the tax of a line.

Rates are percentages per tax region and tax class (catalog.TAX_CLASSES). A store either shows
prices with tax included (Japan, India, Iceland) or adds tax at the till (the United States);
that is Store.prices_include_tax.

The tax of a line is worked out from the line's net amount, after its discount:

- tax added at the till: tax = net x rate / 100, and the line's total is net + tax;
- tax included in the price: tax = net x rate / (100 + rate), the part of net that is tax, and
  the line's total is net.

Either way the tax is rounded half-up to a whole minor unit (money.round_half_up), line by line.
"""

from decimal import Decimal

from .errors import DataError
from .money import round_half_up, to_decimal

# The rates the chain uses today, in percent. An export may bring its own (tax-rates.json).
DEFAULT_RATES = {
    "JP": {"standard": "10", "reduced": "8", "exempt": "0"},
    "US-AZ-PHX": {"standard": "8.6", "reduced": "2", "exempt": "0"},
    "IN-KA": {"standard": "18", "reduced": "5", "exempt": "0"},
    "IS": {"standard": "24", "reduced": "11", "exempt": "0"},
}


class TaxTable:
    """Tax rates by region and tax class, as Decimals in percent."""

    def __init__(self, rates=None):
        self._rates = {}
        for region, classes in (DEFAULT_RATES if rates is None else rates).items():
            self._rates[region] = {name: _parse_rate(region, name, value) for name, value in classes.items()}

    def rate(self, region, tax_class):
        """The rate of a tax class in a region, in percent; DataError when the table has none."""
        try:
            return self._rates[region][tax_class]
        except KeyError:
            raise DataError(f"no tax rate for class {tax_class!r} in region {region!r}") from None

    def regions(self):
        return sorted(self._rates)

    def to_dict(self):
        return {region: {name: str(rate) for name, rate in classes.items()} for region, classes in self._rates.items()}


def _parse_rate(region, name, value):
    try:
        rate = to_decimal(value)
    except (TypeError, ArithmeticError):
        raise DataError(f"tax rate of {region}/{name} is not a number: {value!r}") from None
    if rate < 0 or rate >= 100:
        raise DataError(f"tax rate of {region}/{name} out of range: {value!r}")
    return rate


def line_tax(net, rate, *, included):
    """The tax of a line whose net amount is `net` minor units, at `rate` percent.

    With included=True the price already holds the tax and the result is the part of `net` that
    is tax; otherwise it is the tax to add on top. Rounded half-up to a whole minor unit."""
    rate = to_decimal(rate)
    if rate == 0 or net == 0:
        return 0
    if included:
        return round_half_up(Decimal(net) * rate / (100 + rate))
    return round_half_up(Decimal(net) * rate / 100)


def line_total(net, tax_amount, *, included):
    """What the customer pays for a line: net when the tax is included, net + tax otherwise."""
    return net if included else net + tax_amount
