"""Pallets: where each one stands and what is on it."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "pallets"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class PalletService:
    """Adds, changes and retires pallets; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, location, sku, quantity, lot, best_before):
        """Add a pallet; returns its id."""
        if not location:
            raise ValueError("a location is required")
        if not sku:
            raise ValueError("a sku is required")
        if not lot:
            raise ValueError("a lot is required")
        if not best_before:
            raise ValueError("a best before is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "location": location,
            "sku": sku,
            "quantity": quantity,
            "lot": lot,
            "best_before": best_before,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "pallet.created", f"pallet:{new_id}", {"location": location})
        return new_id

    def get(self, pallet_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (pallet_id,))
        return rows[0] if rows else None

    def set_best_before(self, actor, pallet_id, value):
        """Change the best before of a pallet; returns False when it already had that value."""
        current = self.get(pallet_id)
        if current is None:
            raise KeyError(pallet_id)
        if current["best_before"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"best_before": value}, "id = ?", (pallet_id,))
        self.audit.record(actor, "pallet.best_before_changed", f"pallet:{pallet_id}",
                          {"from": current["best_before"], "to": value})
        return True

    def set_sku(self, actor, pallet_id, value):
        """Change the sku of a pallet; returns False when it already had that value."""
        current = self.get(pallet_id)
        if current is None:
            raise KeyError(pallet_id)
        if current["sku"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"sku": value}, "id = ?", (pallet_id,))
        self.audit.record(actor, "pallet.sku_changed", f"pallet:{pallet_id}",
                          {"from": current["sku"], "to": value})
        return True

    def set_quantity(self, actor, pallet_id, value):
        """Change the quantity of a pallet; returns False when it already had that value."""
        current = self.get(pallet_id)
        if current is None:
            raise KeyError(pallet_id)
        if current["quantity"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"quantity": value}, "id = ?", (pallet_id,))
        self.audit.record(actor, "pallet.quantity_changed", f"pallet:{pallet_id}",
                          {"from": current["quantity"], "to": value})
        return True

    def retire(self, actor, pallet_id, reason):
        """Take a pallet out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (pallet_id,))
        if changed:
            self.audit.record(actor, "pallet.retired", f"pallet:{pallet_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="location, id", limit=limit)

    def history(self, pallet_id):
        """The audit entries about one pallet, oldest first."""
        return history(self.db, f"pallet:{pallet_id}")


def count_pallets(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_best_before(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE best_before = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about pallets were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("pallet:%",)
    )[0]
