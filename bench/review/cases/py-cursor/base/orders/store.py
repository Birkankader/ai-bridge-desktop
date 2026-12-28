"""Queries over the orders table (id INTEGER PRIMARY KEY, customer_id, total_cents, created_at)."""

import sqlite3

PAGE_SIZE = 50


def connect(path):
    connection = sqlite3.connect(path)
    connection.row_factory = sqlite3.Row
    return connection


def list_orders(connection, customer_id, page=1, page_size=PAGE_SIZE):
    """One page of a customer's orders, newest first. Pages start at 1; a page past the end is empty."""
    offset = (page - 1) * page_size
    rows = connection.execute(
        "SELECT id, customer_id, total_cents, created_at FROM orders"
        " WHERE customer_id = ? ORDER BY id DESC LIMIT ? OFFSET ?",
        (customer_id, page_size, offset),
    )
    return [dict(row) for row in rows]


def count_orders(connection, customer_id):
    row = connection.execute(
        "SELECT COUNT(*) AS n FROM orders WHERE customer_id = ?", (customer_id,)
    ).fetchone()
    return row["n"]
