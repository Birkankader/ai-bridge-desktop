"""Holds on orders: credit checks, address problems, customer requests."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "order_holds"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class OrderHoldService:
    """Adds, changes and closes order holds; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, order_id, reason, placed_by, until):
        """Add a order hold; returns its id."""
        if not until:
            raise ValueError("a until is required")
        cursor = self.db.conn.execute(
            "INSERT INTO order_holds (order_id, reason, placed_by, until, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (order_id, reason, placed_by, until, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "order_hold.created", f"order_hold:{new_id}", {"order_id": order_id})
        return new_id

    def get(self, order_hold_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (order_hold_id,))
        return rows[0] if rows else None

    def set_order_id(self, actor, order_hold_id, value):
        """Change the order id of a order hold; returns False when it already had that value."""
        current = self.get(order_hold_id)
        if current is None:
            raise KeyError(order_hold_id)
        if current["order_id"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"order_id": value}, "id = ?", (order_hold_id,))
        self.audit.record(actor, "order_hold.order_id_changed", f"order_hold:{order_hold_id}",
                          {"from": current["order_id"], "to": value})
        return True

    def set_placed_by(self, actor, order_hold_id, value):
        """Change the placed by of a order hold; returns False when it already had that value."""
        current = self.get(order_hold_id)
        if current is None:
            raise KeyError(order_hold_id)
        if current["placed_by"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"placed_by": value}, "id = ?", (order_hold_id,))
        self.audit.record(actor, "order_hold.placed_by_changed", f"order_hold:{order_hold_id}",
                          {"from": current["placed_by"], "to": value})
        return True

    def set_until(self, actor, order_hold_id, value):
        """Change the until of a order hold; returns False when it already had that value."""
        current = self.get(order_hold_id)
        if current is None:
            raise KeyError(order_hold_id)
        if current["until"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"until": value}, "id = ?", (order_hold_id,))
        self.audit.record(actor, "order_hold.until_changed", f"order_hold:{order_hold_id}",
                          {"from": current["until"], "to": value})
        return True

    def close(self, actor, order_hold_id, reason):
        """Take a order hold out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (order_hold_id,))
        if changed:
            self.audit.record(actor, "order_hold.closed", f"order_hold:{order_hold_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="order_id, id", limit=limit)

    def history(self, order_hold_id):
        """The audit entries about one order hold, oldest first."""
        return history(self.db, f"order_hold:{order_hold_id}")

    def import_many(self, actor, rows):
        """Add many order holds at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "order_hold.created", f"order_hold:{new_id}", {"bulk": True}) for new_id in ids)
        return ids

    def last_changed_by(self, order_hold_id):
        """Who changed this order hold last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"order_hold:{order_hold_id}",),
        )
        return dict(row) if row else None


def count_order_holds(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_order_id(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE order_id = ? ORDER BY id", (value,))
