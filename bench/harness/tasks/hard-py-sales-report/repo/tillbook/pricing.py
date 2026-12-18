"""What an order costs: from the till's lines to the total the customer pays.

Every line is priced on its own, in these steps:

1. gross = unit price x quantity;
2. discount: the best promotion the store runs on the order's business day for the product
   (promotions.py); or, when none applies, the member discount of the order's tier
   (loyalty.py); or nothing;
3. net = gross - discount;
4. tax of net, at the rate of the store's tax region and the product's tax class (tax.py);
5. total = net + tax where tax is added at the till, net where prices include tax.

An order's gross, discount, tax and total are the sums of its lines'; nothing is rounded at the
order level. The business day of an order is its date on the store's clock (clock.py).
"""

from dataclasses import dataclass
from datetime import date

from . import loyalty, tax
from .money import sum_amounts
from .orders import Order


@dataclass(frozen=True)
class PricedLine:
    """A line with its amounts worked out (all in minor units)."""

    sku: str
    quantity: int
    unit_price: int
    gross: int
    promotion: str | None
    promotion_discount: int
    member_discount: int
    net: int
    tax_rate: object
    tax: int
    total: int

    @property
    def discount(self):
        """Promotion and member discount together (at most one of them is not zero)."""
        return self.promotion_discount + self.member_discount


@dataclass(frozen=True)
class PricedOrder:
    """An order with its priced lines, and the store and business day it was priced for."""

    order: Order
    store: object
    business_day: date
    lines: tuple

    @property
    def gross(self):
        return sum_amounts(line.gross for line in self.lines)

    @property
    def discount(self):
        return sum_amounts(line.discount for line in self.lines)

    @property
    def promotion_discount(self):
        return sum_amounts(line.promotion_discount for line in self.lines)

    @property
    def member_discount(self):
        return sum_amounts(line.member_discount for line in self.lines)

    @property
    def net(self):
        return sum_amounts(line.net for line in self.lines)

    @property
    def tax(self):
        return sum_amounts(line.tax for line in self.lines)

    @property
    def total(self):
        """What the customer pays for the order."""
        return sum_amounts(line.total for line in self.lines)

    @property
    def balance(self):
        """What was paid less what the order costs: 0 when the till charged the right amount."""
        return self.order.paid - self.total


class PriceEngine:
    """Prices orders with an export's stores, catalog, promotions and tax rates."""

    def __init__(self, stores, catalog, promotions, taxes):
        self._stores = stores
        self._catalog = catalog
        self._promotions = promotions
        self._taxes = taxes

    def price_order(self, order):
        """The PricedOrder of an order."""
        store = self._stores.get(order.store)
        day = store.business_day(order.placed_at)
        lines = tuple(self.price_line(store, day, line, order.member_tier) for line in order.lines)
        return PricedOrder(order=order, store=store, business_day=day, lines=lines)

    def price_line(self, store, day, line, member_tier=None):
        """The PricedLine of one order line, sold at `store` on business day `day`."""
        product = self._catalog.get(line.sku)
        gross = line.gross
        promotion, promotion_discount = self._promotions.best(store.code, day, product, line.unit_price, line.quantity)
        member = 0
        if promotion is None:
            member = loyalty.member_discount(gross, member_tier)
        net = gross - promotion_discount - member
        rate = self._taxes.rate(store.tax_region, product.tax_class)
        line_tax = tax.line_tax(net, rate, included=store.prices_include_tax)
        return PricedLine(
            sku=line.sku,
            quantity=line.quantity,
            unit_price=line.unit_price,
            gross=gross,
            promotion=promotion.code if promotion else None,
            promotion_discount=promotion_discount,
            member_discount=member,
            net=net,
            tax_rate=rate,
            tax=line_tax,
            total=tax.line_total(net, line_tax, included=store.prices_include_tax),
        )
