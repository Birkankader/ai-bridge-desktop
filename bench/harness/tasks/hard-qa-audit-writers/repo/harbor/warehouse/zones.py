"""Zones of the building: ambient, chilled, frozen, hazardous."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "zones"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class ZoneService:
    """Adds, changes and retires zones; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, code, temperature_c, kind, capacity_pallets):
        """Add a zone; returns its id."""
        if not code:
            raise ValueError("a code is required")
        if capacity_pallets < 0:
            raise ValueError("capacity pallets cannot be negative")
        cursor = self.db.conn.execute(
            "INSERT INTO zones (code, temperature_c, kind, capacity_pallets, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (code, temperature_c, kind, capacity_pallets, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "zone.created", f"zone:{new_id}", {"code": code})
        return new_id

    def get(self, zone_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (zone_id,))
        return rows[0] if rows else None

    def set_capacity_pallets(self, actor, zone_id, value):
        """Change the capacity pallets of a zone; returns False when it already had that value."""
        current = self.get(zone_id)
        if current is None:
            raise KeyError(zone_id)
        if current["capacity_pallets"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"capacity_pallets": value}, "id = ?", (zone_id,))
        self.audit.record(actor, "zone.capacity_pallets_changed", f"zone:{zone_id}",
                          {"from": current["capacity_pallets"], "to": value})
        return True

    def set_kind(self, actor, zone_id, value):
        """Change the kind of a zone; returns False when it already had that value."""
        current = self.get(zone_id)
        if current is None:
            raise KeyError(zone_id)
        if current["kind"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"kind": value}, "id = ?", (zone_id,))
        self.audit.record(actor, "zone.kind_changed", f"zone:{zone_id}",
                          {"from": current["kind"], "to": value})
        return True

    def retire(self, actor, zone_id, reason):
        """Take a zone out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (zone_id,))
        if changed:
            self.audit.record(actor, "zone.retired", f"zone:{zone_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="code, id", limit=limit)

    def history(self, zone_id):
        """The audit entries about one zone, oldest first."""
        return history(self.db, f"zone:{zone_id}")

    def import_many(self, actor, rows):
        """Add many zones at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "zone.created", f"zone:{new_id}", {"bulk": True}) for new_id in ids)
        return ids

    def last_changed_by(self, zone_id):
        """Who changed this zone last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"zone:{zone_id}",),
        )
        return dict(row) if row else None


def count_zones(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_temperature_c(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE temperature_c = ? ORDER BY id", (value,))
