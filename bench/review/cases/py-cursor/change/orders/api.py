"""What the web layer calls. Every function returns plain data ready for JSON."""

from orders import store


def orders_page(connection, customer_id, query):
    """GET /customers/<id>/orders?before=<cursor>"""
    before = query.get("before")
    orders, following = store.list_orders(
        connection, customer_id, before=int(before) if before else None
    )
    return {
        "orders": orders,
        "next": following,
        "total": store.count_orders(connection, customer_id),
    }
