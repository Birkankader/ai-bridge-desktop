"""One-off: give every order placed before the audit trail existed a "created" entry.

Run once by hand in March 2024: python scripts/backfill_audit.py warehouse.db
"""

import sqlite3
import sys


def backfill(conn):
    rows = conn.execute(
        "SELECT o.id, o.placed_at FROM orders o WHERE NOT EXISTS ("
        " SELECT 1 FROM audit_log a WHERE a.entity = 'order:' || o.id AND a.action = 'order.created')"
    ).fetchall()
    conn.executemany(
        "INSERT INTO audit_log (actor, action, entity, details, created_at) VALUES ('backfill', 'order.created', ?, '{}', ?)",
        [(f"order:{order_id}", placed_at) for order_id, placed_at in rows],
    )
    conn.commit()
    return len(rows)


if __name__ == "__main__":
    print(backfill(sqlite3.connect(sys.argv[1])), "orders backfilled")
