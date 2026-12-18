"""An export loaded and priced: what the reports and the command line work with."""

from . import returns, storage
from .pricing import PriceEngine


class Ledger:
    """A Dataset with a price engine and a cache of priced orders and refund amounts."""

    def __init__(self, dataset):
        self.dataset = dataset
        self.engine = PriceEngine(dataset.stores, dataset.catalog, dataset.promotions, dataset.taxes)
        self._priced = {}
        self._refund_amounts = {}

    @classmethod
    def load(cls, folder):
        """The Ledger of an export folder."""
        return cls(storage.load_dataset(folder))

    @property
    def stores(self):
        return self.dataset.stores

    @property
    def catalog(self):
        return self.dataset.catalog

    @property
    def repository(self):
        return self.dataset.repository

    def store(self, code):
        return self.dataset.stores.get(code)

    def priced(self, order):
        """The PricedOrder of an order, worked out once."""
        priced = self._priced.get(order.order_id)
        if priced is None:
            priced = self.engine.price_order(order)
            self._priced[order.order_id] = priced
        return priced

    def priced_order(self, order_id):
        return self.priced(self.repository.order(order_id))

    def priced_orders_on(self, store_code, day):
        """The priced completed orders of a store's business day, oldest first."""
        return [self.priced(order) for order in self.repository.orders_on(store_code, day)]

    def refund_amount(self, refund):
        """What a refund gives back, by the rules of returns.py."""
        amount = self._refund_amounts.get(refund.refund_id)
        if amount is None:
            amount = returns.refund_amount(self.priced_order(refund.order_id), refund)
            self._refund_amounts[refund.refund_id] = amount
        return amount

    def refunds_on(self, store_code, day):
        """(refund, amount) for the refunds of a store's business day, oldest first."""
        return [(refund, self.refund_amount(refund)) for refund in self.repository.refunds_on(store_code, day)]
