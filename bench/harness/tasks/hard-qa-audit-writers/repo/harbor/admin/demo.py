"""The demo warehouse the sales team shows to prospects."""

import datetime

from harbor.audit.constants import ARCHIVE_TABLE, AUDIT_TABLE

DEMO_TABLES = ("pick_lists", "packages", "shipments", "orders")

DEMO_ORDERS = [
    ("ACME-1001", "open", 12900),
    ("ACME-1002", "picking", 4500),
    ("ACME-1003", "packed", 30750),
    ("ACME-1004", "shipped", 1999),
]


def reset_demo_data(conn):
    """Empty what the demo fills, so the next demo starts from a clean warehouse."""
    cursor = conn.cursor()
    for table in DEMO_TABLES + (AUDIT_TABLE,):
        cursor.execute(f"DELETE FROM {table}")
    conn.commit()


def demo_is_empty(conn):
    for table in DEMO_TABLES + (ARCHIVE_TABLE,):
        if conn.execute(f"SELECT COUNT(*) FROM {table}").fetchone()[0]:
            return False
    return True


def load_demo_data(conn, audit):
    """Fill the demo warehouse with a few orders in every state."""
    today = datetime.date.today().isoformat()
    for number, status, total in DEMO_ORDERS:
        cursor = conn.execute(
            "INSERT INTO orders (number, status, total_cents, placed_at) VALUES (?, ?, ?, ?)",
            (number, status, total, today),
        )
        audit.record("demo", "order.created", f"order:{cursor.lastrowid}", {"number": number})
    conn.commit()
