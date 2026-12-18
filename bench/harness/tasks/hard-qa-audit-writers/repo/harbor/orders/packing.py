"""Packing stations and their printers and scales."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "packing_stations"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class PackingStationService:
    """Adds, changes and archives packing stations; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, name, printer, scale_id, zone):
        """Add a packing station; returns its id."""
        if not name:
            raise ValueError("a name is required")
        cursor = self.db.conn.execute(
            "INSERT INTO packing_stations (name, printer, scale_id, zone, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (name, printer, scale_id, zone, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "packing_station.created", f"packing_station:{new_id}", {"name": name})
        return new_id

    def get(self, packing_station_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (packing_station_id,))
        return rows[0] if rows else None

    def set_name(self, actor, packing_station_id, value):
        """Change the name of a packing station; returns False when it already had that value."""
        current = self.get(packing_station_id)
        if current is None:
            raise KeyError(packing_station_id)
        if current["name"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"name": value}, "id = ?", (packing_station_id,))
        self.audit.record(actor, "packing_station.name_changed", f"packing_station:{packing_station_id}",
                          {"from": current["name"], "to": value})
        return True

    def set_scale_id(self, actor, packing_station_id, value):
        """Change the scale id of a packing station; returns False when it already had that value."""
        current = self.get(packing_station_id)
        if current is None:
            raise KeyError(packing_station_id)
        if current["scale_id"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"scale_id": value}, "id = ?", (packing_station_id,))
        self.audit.record(actor, "packing_station.scale_id_changed", f"packing_station:{packing_station_id}",
                          {"from": current["scale_id"], "to": value})
        return True

    def archive(self, actor, packing_station_id, reason):
        """Take a packing station out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (packing_station_id,))
        if changed:
            self.audit.record(actor, "packing_station.archived", f"packing_station:{packing_station_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="name, id", limit=limit)

    def history(self, packing_station_id):
        """The audit entries about one packing station, oldest first."""
        return history(self.db, f"packing_station:{packing_station_id}")

    def last_changed_by(self, packing_station_id):
        """Who changed this packing station last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"packing_station:{packing_station_id}",),
        )
        return dict(row) if row else None


def count_packing_stations(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_zone(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE zone = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about packing stations were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("packing_station:%",)
    )[0]
