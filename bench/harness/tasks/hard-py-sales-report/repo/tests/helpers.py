"""Small datasets for the tests, built in memory."""

import pathlib

from tillbook import clock
from tillbook.catalog import Product
from tillbook.ledger import Ledger
from tillbook.orders import Order, OrderLine
from tillbook.payments import Payment
from tillbook.returns import Refund, ReturnedItem
from tillbook.storage import Dataset
from tillbook.stores import Store

EXPORT = pathlib.Path(__file__).resolve().parent.parent / "data"

PRODUCTS = [
    Product("B001", "Croissant", "bakery", "reduced"),
    Product("V003", "Cola 350 ml", "beverages", "standard"),
    Product("S001", "Potato chips", "snacks", "reduced"),
    Product("H002", "Dish soap", "household", "standard"),
    Product("N001", "Daily newspaper", "newspapers", "exempt"),
]


def make_store(code="RKV-09", zone="Atlantic/Reykjavik", currency="ISK", region="IS", included=True):
    return Store(code=code, name=f"Test store {code}", zone_name=zone, currency=currency,
                 tax_region=region, prices_include_tax=included)


def make_dataset(stores, promotions=()):
    return Dataset.empty(stores=stores, products=PRODUCTS, promotions=promotions)


def make_order(order_id, store, at, lines, member=None, paid=None, method="card", status="completed"):
    """An order; `lines` are (sku, quantity, unit price), `paid` one payment of that amount."""
    payments = () if paid is None else (Payment(method, paid),)
    return Order(
        order_id=order_id,
        store=store,
        placed_at=clock.parse_instant(at),
        lines=tuple(OrderLine(sku, quantity, price) for sku, quantity, price in lines),
        payments=payments,
        member_tier=member,
        status=status,
    )


def make_refund(refund_id, order_id, store, at, items, payout, method="card"):
    """A refund; `items` are (line index, quantity)."""
    return Refund(
        refund_id=refund_id,
        order_id=order_id,
        store=store,
        refunded_at=clock.parse_instant(at),
        items=tuple(ReturnedItem(line, quantity) for line, quantity in items),
        payout=payout,
        method=method,
    )


def ledger_of(dataset, orders=(), refunds=()):
    for order in orders:
        dataset.repository.add_order(order)
    for refund in refunds:
        dataset.repository.add_refund(refund)
    return Ledger(dataset)
