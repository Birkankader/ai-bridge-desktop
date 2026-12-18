"""Back orders: lines that could not ship because the stock was not there."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "backorders"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class BackorderService:
    """Adds, changes and closes backorders; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, order_id, sku, quantity, expected_on):
        """Add a backorder; returns its id."""
        if order_id < 0:
            raise ValueError("order id cannot be negative")
        if quantity < 0:
            raise ValueError("quantity cannot be negative")
        if not expected_on:
            raise ValueError("a expected on is required")
        cursor = self.db.conn.execute(
            "INSERT INTO backorders (order_id, sku, quantity, expected_on, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (order_id, sku, quantity, expected_on, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "backorder.created", f"backorder:{new_id}", {"order_id": order_id})
        return new_id

    def get(self, backorder_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (backorder_id,))
        return rows[0] if rows else None

    def set_quantity(self, actor, backorder_id, value):
        """Change the quantity of a backorder; returns False when it already had that value."""
        current = self.get(backorder_id)
        if current is None:
            raise KeyError(backorder_id)
        if current["quantity"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"quantity": value}, "id = ?", (backorder_id,))
        self.audit.record(actor, "backorder.quantity_changed", f"backorder:{backorder_id}",
                          {"from": current["quantity"], "to": value})
        return True

    def set_sku(self, actor, backorder_id, value):
        """Change the sku of a backorder; returns False when it already had that value."""
        current = self.get(backorder_id)
        if current is None:
            raise KeyError(backorder_id)
        if current["sku"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"sku": value}, "id = ?", (backorder_id,))
        self.audit.record(actor, "backorder.sku_changed", f"backorder:{backorder_id}",
                          {"from": current["sku"], "to": value})
        return True

    def close(self, actor, backorder_id, reason):
        """Take a backorder out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (backorder_id,))
        if changed:
            self.audit.record(actor, "backorder.closed", f"backorder:{backorder_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="order_id, id", limit=limit)

    def history(self, backorder_id):
        """The audit entries about one backorder, oldest first."""
        return history(self.db, f"backorder:{backorder_id}")

    def import_many(self, actor, rows):
        """Add many backorders at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "backorder.created", f"backorder:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_backorders(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_sku(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE sku = ? ORDER BY id", (value,))
