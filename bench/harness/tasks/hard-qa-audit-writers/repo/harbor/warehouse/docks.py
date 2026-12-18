"""Loading docks."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "docks"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class DockService:
    """Adds, changes and closes docks; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, name, door_width_cm, kind, zone):
        """Add a dock; returns its id."""
        if not name:
            raise ValueError("a name is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "name": name,
            "door_width_cm": door_width_cm,
            "kind": kind,
            "zone": zone,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "dock.created", f"dock:{new_id}", {"name": name})
        return new_id

    def get(self, dock_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (dock_id,))
        return rows[0] if rows else None

    def set_name(self, actor, dock_id, value):
        """Change the name of a dock; returns False when it already had that value."""
        current = self.get(dock_id)
        if current is None:
            raise KeyError(dock_id)
        if current["name"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"name": value}, "id = ?", (dock_id,))
        self.audit.record(actor, "dock.name_changed", f"dock:{dock_id}",
                          {"from": current["name"], "to": value})
        return True

    def set_door_width_cm(self, actor, dock_id, value):
        """Change the door width cm of a dock; returns False when it already had that value."""
        current = self.get(dock_id)
        if current is None:
            raise KeyError(dock_id)
        if current["door_width_cm"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"door_width_cm": value}, "id = ?", (dock_id,))
        self.audit.record(actor, "dock.door_width_cm_changed", f"dock:{dock_id}",
                          {"from": current["door_width_cm"], "to": value})
        return True

    def close(self, actor, dock_id, reason):
        """Take a dock out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (dock_id,))
        if changed:
            self.audit.record(actor, "dock.closed", f"dock:{dock_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="name, id", limit=limit)

    def history(self, dock_id):
        """The audit entries about one dock, oldest first."""
        return history(self.db, f"dock:{dock_id}")

    def import_many(self, actor, rows):
        """Add many docks at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "dock.created", f"dock:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_docks(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_door_width_cm(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE door_width_cm = ? ORDER BY id", (value,))
