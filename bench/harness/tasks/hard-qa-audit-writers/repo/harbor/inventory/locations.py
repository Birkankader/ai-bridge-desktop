"""Storage locations: aisle, bay and level, and what each can hold."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "locations"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class LocationService:
    """Adds, changes and disables locations; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, aisle, bay, level, max_weight_kg, kind):
        """Add a location; returns its id."""
        if not aisle:
            raise ValueError("a aisle is required")
        if bay < 0:
            raise ValueError("bay cannot be negative")
        if level < 0:
            raise ValueError("level cannot be negative")
        if max_weight_kg < 0:
            raise ValueError("max weight kg cannot be negative")
        new_id = insert_row(self.db.conn, TABLE, {
            "aisle": aisle,
            "bay": bay,
            "level": level,
            "max_weight_kg": max_weight_kg,
            "kind": kind,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "location.created", f"location:{new_id}", {"aisle": aisle})
        return new_id

    def get(self, location_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (location_id,))
        return rows[0] if rows else None

    def set_kind(self, actor, location_id, value):
        """Change the kind of a location; returns False when it already had that value."""
        current = self.get(location_id)
        if current is None:
            raise KeyError(location_id)
        if current["kind"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"kind": value}, "id = ?", (location_id,))
        self.audit.record(actor, "location.kind_changed", f"location:{location_id}",
                          {"from": current["kind"], "to": value})
        return True

    def set_level(self, actor, location_id, value):
        """Change the level of a location; returns False when it already had that value."""
        current = self.get(location_id)
        if current is None:
            raise KeyError(location_id)
        if current["level"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"level": value}, "id = ?", (location_id,))
        self.audit.record(actor, "location.level_changed", f"location:{location_id}",
                          {"from": current["level"], "to": value})
        return True

    def disable(self, actor, location_id, reason):
        """Take a location out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (location_id,))
        if changed:
            self.audit.record(actor, "location.disabled", f"location:{location_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="aisle, id", limit=limit)

    def history(self, location_id):
        """The audit entries about one location, oldest first."""
        return history(self.db, f"location:{location_id}")

    def last_changed_by(self, location_id):
        """Who changed this location last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"location:{location_id}",),
        )
        return dict(row) if row else None


def count_locations(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_max_weight_kg(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE max_weight_kg = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about locations were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("location:%",)
    )[0]
