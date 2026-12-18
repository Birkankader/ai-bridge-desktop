"""Reports over customers and orders. The README documents what each returns."""

import datetime

from .names import display_name


def top_customers(conn, limit=5):
    """Customers by the total of their orders that were not cancelled, highest first, then by id."""
    rows = conn.execute(
        "SELECT customer_id, given_name, family_name, order_count, total_cents FROM customer_order_summary"
        " WHERE order_count > 0 ORDER BY total_cents DESC, customer_id LIMIT ?",
        (limit,),
    )
    return [
        {"id": row["customer_id"], "name": display_name(row["given_name"], row["family_name"]),
         "orders": row["order_count"], "total_cents": row["total_cents"]}
        for row in rows
    ]


def customers_by_city(conn):
    """{city: [display names]}: cities alphabetically, names by display name ignoring case, then id."""
    rows = conn.execute(
        "SELECT city, given_name, family_name FROM customers WHERE city IS NOT NULL AND city != ''"
        " ORDER BY city, display_name(given_name, family_name) COLLATE NOCASE, id"
    )
    out = {}
    for row in rows:
        out.setdefault(row["city"], []).append(display_name(row["given_name"], row["family_name"]))
    return out


def overdue_orders(conn, today, days=30):
    """Open orders placed more than `days` days before `today`, oldest first, then by order id."""
    cutoff = (today - datetime.timedelta(days=days)).isoformat()
    rows = conn.execute(
        "SELECT o.id, o.placed_at, o.total_cents, c.given_name, c.family_name"
        " FROM orders o JOIN customers c ON c.id = o.customer_id"
        " WHERE o.status = 'open' AND o.placed_at < ?"
        " ORDER BY o.placed_at, o.id",
        (cutoff,),
    )
    return [
        {"order": row["id"], "customer": display_name(row["given_name"], row["family_name"]),
         "placed_at": row["placed_at"], "total_cents": row["total_cents"]}
        for row in rows
    ]


def duplicate_names(conn):
    """[(name, [ids])] for display names that more than one customer has, ignoring case."""
    groups = {}
    for row in conn.execute("SELECT id, given_name, family_name FROM customers ORDER BY id"):
        name = display_name(row["given_name"], row["family_name"])
        groups.setdefault(name.casefold(), (name, []))[1].append(row["id"])
    found = [(name, ids) for name, ids in groups.values() if len(ids) > 1]
    return sorted(found, key=lambda item: (item[0].casefold(), item[1][0]))
