"""What the web layer calls. Every function returns plain data ready for JSON."""

from orders import store


def orders_page(connection, customer_id, query):
    """GET /customers/<id>/orders?page=2"""
    page = int(query.get("page", 1))
    if page < 1:
        raise ValueError("page starts at 1")
    return {
        "orders": store.list_orders(connection, customer_id, page=page),
        "total": store.count_orders(connection, customer_id),
    }
