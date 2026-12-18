"""Purchase orders: what we expect to receive, and when."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "purchase_orders"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class PurchaseOrderService:
    """Adds, changes and closes purchase orders; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, supplier_id, number, expected_on, status):
        """Add a purchase order; returns its id."""
        cursor = self.db.conn.execute(
            "INSERT INTO purchase_orders (supplier_id, number, expected_on, status, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (supplier_id, number, expected_on, status, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "purchase_order.created", f"purchase_order:{new_id}", {"supplier_id": supplier_id})
        return new_id

    def get(self, purchase_order_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (purchase_order_id,))
        return rows[0] if rows else None

    def set_status(self, actor, purchase_order_id, value):
        """Change the status of a purchase order; returns False when it already had that value."""
        current = self.get(purchase_order_id)
        if current is None:
            raise KeyError(purchase_order_id)
        if current["status"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"status": value}, "id = ?", (purchase_order_id,))
        self.audit.record(actor, "purchase_order.status_changed", f"purchase_order:{purchase_order_id}",
                          {"from": current["status"], "to": value})
        return True

    def set_expected_on(self, actor, purchase_order_id, value):
        """Change the expected on of a purchase order; returns False when it already had that value."""
        current = self.get(purchase_order_id)
        if current is None:
            raise KeyError(purchase_order_id)
        if current["expected_on"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"expected_on": value}, "id = ?", (purchase_order_id,))
        self.audit.record(actor, "purchase_order.expected_on_changed", f"purchase_order:{purchase_order_id}",
                          {"from": current["expected_on"], "to": value})
        return True

    def set_number(self, actor, purchase_order_id, value):
        """Change the number of a purchase order; returns False when it already had that value."""
        current = self.get(purchase_order_id)
        if current is None:
            raise KeyError(purchase_order_id)
        if current["number"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"number": value}, "id = ?", (purchase_order_id,))
        self.audit.record(actor, "purchase_order.number_changed", f"purchase_order:{purchase_order_id}",
                          {"from": current["number"], "to": value})
        return True

    def close(self, actor, purchase_order_id, reason):
        """Take a purchase order out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (purchase_order_id,))
        if changed:
            self.audit.record(actor, "purchase_order.closed", f"purchase_order:{purchase_order_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="supplier_id, id", limit=limit)

    def history(self, purchase_order_id):
        """The audit entries about one purchase order, oldest first."""
        return history(self.db, f"purchase_order:{purchase_order_id}")

    def import_many(self, actor, rows):
        """Add many purchase orders at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "purchase_order.created", f"purchase_order:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_purchase_orders(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_number(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE number = ? ORDER BY id", (value,))
