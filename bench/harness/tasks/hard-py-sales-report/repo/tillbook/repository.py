"""The orders and refunds of an export, indexed for the reports.

Orders and refunds are kept per store, oldest first. The questions the reports ask are "which
orders and refunds belong to this business day of this store", which the store's business days
answer (clock.py: a business day is the store's local calendar day).
"""

import bisect

from . import clock
from .errors import DataError, UnknownOrder


class OrderRepository:
    """Orders and refunds by store, in the order they happened."""

    def __init__(self, stores):
        self._stores = stores
        self._orders = {}
        self._orders_by_store = {}
        self._order_times = {}
        self._refunds = {}
        self._refunds_by_store = {}

    # Adding --------------------------------------------------------------------------------------

    def add_order(self, order):
        """Add an order; DataError for an id already used, UnknownStore for a store not listed."""
        self._stores.get(order.store)
        if order.order_id in self._orders:
            raise DataError(f"order {order.order_id!r} is listed twice")
        self._orders[order.order_id] = order
        orders = self._orders_by_store.setdefault(order.store, [])
        times = self._order_times.setdefault(order.store, [])
        index = bisect.bisect_right(times, order.placed_at)
        times.insert(index, order.placed_at)
        orders.insert(index, order)

    def add_refund(self, refund):
        """Add a refund of an order already added, at the same store."""
        self._stores.get(refund.store)
        if refund.refund_id in self._refunds:
            raise DataError(f"refund {refund.refund_id!r} is listed twice")
        order = self.order(refund.order_id)
        if order.store != refund.store:
            raise DataError(f"refund {refund.refund_id} at {refund.store} is for an order of {order.store}")
        self._refunds[refund.refund_id] = refund
        refunds = self._refunds_by_store.setdefault(refund.store, [])
        refunds.append(refund)
        refunds.sort(key=lambda item: item.refunded_at)

    # Looking up ----------------------------------------------------------------------------------

    def order(self, order_id):
        """The order with this id; UnknownOrder if there is none."""
        try:
            return self._orders[order_id]
        except KeyError:
            raise UnknownOrder(order_id) from None

    def orders(self, store_code=None):
        """Every order (voided ones too) of a store, or of all stores, oldest first."""
        if store_code is not None:
            return list(self._orders_by_store.get(store_code, ()))
        return sorted(self._orders.values(), key=lambda order: (order.placed_at, order.order_id))

    def refunds(self, store_code=None):
        """Every refund of a store, or of all stores, oldest first."""
        if store_code is not None:
            return list(self._refunds_by_store.get(store_code, ()))
        return sorted(self._refunds.values(), key=lambda refund: (refund.refunded_at, refund.refund_id))

    def refunds_of(self, order_id):
        """The refunds of one order, oldest first."""
        order = self.order(order_id)
        return [refund for refund in self._refunds_by_store.get(order.store, ()) if refund.order_id == order_id]

    def orders_on(self, store_code, day):
        """The completed orders of a store on business day `day`, oldest first."""
        self._stores.get(store_code)
        start, end = clock.day_window(day)
        times = self._order_times.get(store_code, [])
        orders = self._orders_by_store.get(store_code, [])
        first = bisect.bisect_left(times, start)
        last = bisect.bisect_left(times, end)
        return [order for order in orders[first:last] if order.is_completed]

    def refunds_on(self, store_code, day):
        """The refunds a store made on business day `day`, oldest first."""
        self._stores.get(store_code)
        start, end = clock.day_window(day)
        return [refund for refund in self._refunds_by_store.get(store_code, ()) if start <= refund.refunded_at < end]

    def business_days(self, store_code):
        """The business days on which a store has orders or refunds, sorted."""
        store = self._stores.get(store_code)
        days = {store.business_day(order.placed_at) for order in self._orders_by_store.get(store_code, ())}
        days |= {store.business_day(refund.refunded_at) for refund in self._refunds_by_store.get(store_code, ())}
        return sorted(days)

    def __len__(self):
        return len(self._orders)
