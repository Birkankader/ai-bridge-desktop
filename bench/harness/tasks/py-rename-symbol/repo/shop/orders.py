"""Orders and their summaries."""

from shop.users import get_user_name


def order_summary(order):
    """One line describing an order: who bought how many items."""
    buyer = get_user_name(order["user_id"])
    return f"{buyer} bought {len(order['items'])} item(s)"
