"""Checks of an export that loading alone does not make.

Loading refuses what cannot be read at all (bad JSON, unknown stores, duplicate ids). These checks
find what reads fine but cannot be right: a line of a product that is not in the catalog, a
member tier nobody has, a completed order nobody paid for, a refund that returns more units than
were sold. `python -m tillbook check EXPORT` prints them.
"""

from dataclasses import dataclass

from . import loyalty
from .errors import TillbookError


@dataclass(frozen=True)
class Problem:
    """One thing wrong with an export: what is wrong, and the record it is about."""

    record: str
    message: str

    def __str__(self):
        return f"{self.record}: {self.message}"


def check_dataset(dataset):
    """Every Problem of a Dataset, orders first, then refunds, each in file order."""
    problems = []
    for order in dataset.repository.orders():
        problems += _check_order(dataset, order)
    returned = {}
    for refund in dataset.repository.refunds():
        problems += _check_refund(dataset, refund, returned)
    return problems


def _check_order(dataset, order):
    problems = []
    for index, line in enumerate(order.lines):
        if line.sku not in dataset.catalog:
            problems.append(Problem(order.order_id, f"line {index}: product {line.sku} is not in the catalog"))
    try:
        loyalty.member_rate(order.member_tier)
    except TillbookError as error:
        problems.append(Problem(order.order_id, str(error)))
    if order.is_completed and not order.payments:
        problems.append(Problem(order.order_id, "completed order without a payment"))
    if not order.is_completed and order.payments:
        problems.append(Problem(order.order_id, "voided order with a payment"))
    return problems


def _check_refund(dataset, refund, returned):
    problems = []
    order = dataset.repository.order(refund.order_id)
    if not order.is_completed:
        problems.append(Problem(refund.refund_id, f"refunds voided order {order.order_id}"))
    if refund.refunded_at < order.placed_at:
        problems.append(Problem(refund.refund_id, f"made before order {order.order_id} was placed"))
    for item in refund.items:
        if not 0 <= item.line < len(order.lines):
            problems.append(Problem(refund.refund_id, f"order {order.order_id} has no line {item.line}"))
            continue
        key = (order.order_id, item.line)
        returned[key] = returned.get(key, 0) + item.quantity
        sold = order.lines[item.line].quantity
        if returned[key] > sold:
            problems.append(Problem(refund.refund_id, f"line {item.line} of {order.order_id}: {returned[key]} of {sold} units returned"))
    return problems
