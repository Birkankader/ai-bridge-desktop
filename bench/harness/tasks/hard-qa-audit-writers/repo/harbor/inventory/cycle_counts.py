"""Cycle counts: counting one zone at a time instead of closing for a full count."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "cycle_counts"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class CycleCountService:
    """Adds, changes and archives cycle counts; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, zone, planned_for, counter, status):
        """Add a cycle count; returns its id."""
        if not planned_for:
            raise ValueError("a planned for is required")
        if not counter:
            raise ValueError("a counter is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "zone": zone,
            "planned_for": planned_for,
            "counter": counter,
            "status": status,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "cycle_count.created", f"cycle_count:{new_id}", {"zone": zone})
        return new_id

    def get(self, cycle_count_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (cycle_count_id,))
        return rows[0] if rows else None

    def set_status(self, actor, cycle_count_id, value):
        """Change the status of a cycle count; returns False when it already had that value."""
        current = self.get(cycle_count_id)
        if current is None:
            raise KeyError(cycle_count_id)
        if current["status"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"status": value}, "id = ?", (cycle_count_id,))
        self.audit.record(actor, "cycle_count.status_changed", f"cycle_count:{cycle_count_id}",
                          {"from": current["status"], "to": value})
        return True

    def set_counter(self, actor, cycle_count_id, value):
        """Change the counter of a cycle count; returns False when it already had that value."""
        current = self.get(cycle_count_id)
        if current is None:
            raise KeyError(cycle_count_id)
        if current["counter"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"counter": value}, "id = ?", (cycle_count_id,))
        self.audit.record(actor, "cycle_count.counter_changed", f"cycle_count:{cycle_count_id}",
                          {"from": current["counter"], "to": value})
        return True

    def archive(self, actor, cycle_count_id, reason):
        """Take a cycle count out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (cycle_count_id,))
        if changed:
            self.audit.record(actor, "cycle_count.archived", f"cycle_count:{cycle_count_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="zone, id", limit=limit)

    def history(self, cycle_count_id):
        """The audit entries about one cycle count, oldest first."""
        return history(self.db, f"cycle_count:{cycle_count_id}")

    def import_many(self, actor, rows):
        """Add many cycle counts at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "cycle_count.created", f"cycle_count:{new_id}", {"bulk": True}) for new_id in ids)
        return ids

    def last_changed_by(self, cycle_count_id):
        """Who changed this cycle count last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"cycle_count:{cycle_count_id}",),
        )
        return dict(row) if row else None


def count_cycle_counts(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_counter(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE counter = ? ORDER BY id", (value,))
