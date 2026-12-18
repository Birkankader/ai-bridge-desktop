"""Barcodes: one product can have several, one per pack size."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "barcodes"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class BarcodeService:
    """Adds, changes and retires barcodes; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, sku, code, symbology, units):
        """Add a barcode; returns its id."""
        if not code:
            raise ValueError("a code is required")
        cursor = self.db.conn.execute(
            "INSERT INTO barcodes (sku, code, symbology, units, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (sku, code, symbology, units, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "barcode.created", f"barcode:{new_id}", {"sku": sku})
        return new_id

    def get(self, barcode_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (barcode_id,))
        return rows[0] if rows else None

    def set_sku(self, actor, barcode_id, value):
        """Change the sku of a barcode; returns False when it already had that value."""
        current = self.get(barcode_id)
        if current is None:
            raise KeyError(barcode_id)
        if current["sku"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"sku": value}, "id = ?", (barcode_id,))
        self.audit.record(actor, "barcode.sku_changed", f"barcode:{barcode_id}",
                          {"from": current["sku"], "to": value})
        return True

    def set_units(self, actor, barcode_id, value):
        """Change the units of a barcode; returns False when it already had that value."""
        current = self.get(barcode_id)
        if current is None:
            raise KeyError(barcode_id)
        if current["units"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"units": value}, "id = ?", (barcode_id,))
        self.audit.record(actor, "barcode.units_changed", f"barcode:{barcode_id}",
                          {"from": current["units"], "to": value})
        return True

    def set_code(self, actor, barcode_id, value):
        """Change the code of a barcode; returns False when it already had that value."""
        current = self.get(barcode_id)
        if current is None:
            raise KeyError(barcode_id)
        if current["code"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"code": value}, "id = ?", (barcode_id,))
        self.audit.record(actor, "barcode.code_changed", f"barcode:{barcode_id}",
                          {"from": current["code"], "to": value})
        return True

    def retire(self, actor, barcode_id, reason):
        """Take a barcode out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (barcode_id,))
        if changed:
            self.audit.record(actor, "barcode.retired", f"barcode:{barcode_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="sku, id", limit=limit)

    def history(self, barcode_id):
        """The audit entries about one barcode, oldest first."""
        return history(self.db, f"barcode:{barcode_id}")

    def import_many(self, actor, rows):
        """Add many barcodes at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "barcode.created", f"barcode:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_barcodes(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_symbology(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE symbology = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about barcodes were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("barcode:%",)
    )[0]
