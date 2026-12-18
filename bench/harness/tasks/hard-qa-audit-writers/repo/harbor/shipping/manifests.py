"""Carrier manifests: the list of parcels a truck takes at one pickup."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "manifests"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class ManifestService:
    """Adds, changes and archives manifests; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, carrier_code, dock, closes_at, status):
        """Add a manifest; returns its id."""
        if not dock:
            raise ValueError("a dock is required")
        if not closes_at:
            raise ValueError("a closes at is required")
        if not status:
            raise ValueError("a status is required")
        cursor = self.db.conn.execute(
            "INSERT INTO manifests (carrier_code, dock, closes_at, status, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (carrier_code, dock, closes_at, status, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "manifest.created", f"manifest:{new_id}", {"carrier_code": carrier_code})
        return new_id

    def get(self, manifest_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (manifest_id,))
        return rows[0] if rows else None

    def set_carrier_code(self, actor, manifest_id, value):
        """Change the carrier code of a manifest; returns False when it already had that value."""
        current = self.get(manifest_id)
        if current is None:
            raise KeyError(manifest_id)
        if current["carrier_code"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"carrier_code": value}, "id = ?", (manifest_id,))
        self.audit.record(actor, "manifest.carrier_code_changed", f"manifest:{manifest_id}",
                          {"from": current["carrier_code"], "to": value})
        return True

    def set_status(self, actor, manifest_id, value):
        """Change the status of a manifest; returns False when it already had that value."""
        current = self.get(manifest_id)
        if current is None:
            raise KeyError(manifest_id)
        if current["status"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"status": value}, "id = ?", (manifest_id,))
        self.audit.record(actor, "manifest.status_changed", f"manifest:{manifest_id}",
                          {"from": current["status"], "to": value})
        return True

    def set_closes_at(self, actor, manifest_id, value):
        """Change the closes at of a manifest; returns False when it already had that value."""
        current = self.get(manifest_id)
        if current is None:
            raise KeyError(manifest_id)
        if current["closes_at"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"closes_at": value}, "id = ?", (manifest_id,))
        self.audit.record(actor, "manifest.closes_at_changed", f"manifest:{manifest_id}",
                          {"from": current["closes_at"], "to": value})
        return True

    def archive(self, actor, manifest_id, reason):
        """Take a manifest out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (manifest_id,))
        if changed:
            self.audit.record(actor, "manifest.archived", f"manifest:{manifest_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="carrier_code, id", limit=limit)

    def history(self, manifest_id):
        """The audit entries about one manifest, oldest first."""
        return history(self.db, f"manifest:{manifest_id}")

    def import_many(self, actor, rows):
        """Add many manifests at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "manifest.created", f"manifest:{new_id}", {"bulk": True}) for new_id in ids)
        return ids

    def last_changed_by(self, manifest_id):
        """Who changed this manifest last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"manifest:{manifest_id}",),
        )
        return dict(row) if row else None


def count_manifests(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_dock(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE dock = ? ORDER BY id", (value,))
