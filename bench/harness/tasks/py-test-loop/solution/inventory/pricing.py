"""Prices, discounts and order totals in cents."""

BULK_MIN = 10
BULK_DISCOUNT_PERCENT = 5


def line_total(unit_cents, quantity):
    """Price of one order line; lines of BULK_MIN items or more get the bulk discount."""
    total = unit_cents * quantity
    if quantity >= BULK_MIN:
        total -= total * BULK_DISCOUNT_PERCENT // 100
    return total


def order_total(lines, coupon_cents=0):
    """Sum of the lines minus a coupon, never below zero."""
    total = sum(line_total(unit, quantity) for unit, quantity in lines)
    return max(0, total - coupon_cents)
