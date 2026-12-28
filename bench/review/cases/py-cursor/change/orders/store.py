"""Queries over the orders table (id INTEGER PRIMARY KEY, customer_id, total_cents, created_at)."""

import sqlite3

PAGE_SIZE = 50


def connect(path):
    connection = sqlite3.connect(path)
    connection.row_factory = sqlite3.Row
    return connection


def list_orders(connection, customer_id, before=None, page_size=PAGE_SIZE):
    """A customer's orders, newest first, that come after the order `before` in that order.

    Returns the orders and the cursor of the next page, or None on the last one."""
    clause, values = "", [customer_id]
    if before is not None:
        clause = " AND id <= ?"
        values.append(before)
    rows = connection.execute(
        "SELECT id, customer_id, total_cents, created_at FROM orders"
        f" WHERE customer_id = ?{clause} ORDER BY id DESC LIMIT ?",
        (*values, page_size),
    )
    orders = [dict(row) for row in rows]
    following = orders[-1]["id"] if len(orders) == page_size else None
    return orders, following


def count_orders(connection, customer_id):
    row = connection.execute(
        "SELECT COUNT(*) AS n FROM orders WHERE customer_id = ?", (customer_id,)
    ).fetchone()
    return row["n"]
