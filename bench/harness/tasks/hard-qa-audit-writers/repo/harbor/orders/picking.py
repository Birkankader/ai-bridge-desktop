"""Pick waves: the batches of orders a team picks together."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "pick_waves"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class PickWaveService:
    """Adds, changes and archives pick waves; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, zone, starts_at, picker, priority):
        """Add a pick wave; returns its id."""
        if not zone:
            raise ValueError("a zone is required")
        if not starts_at:
            raise ValueError("a starts at is required")
        if priority < 0:
            raise ValueError("priority cannot be negative")
        new_id = insert_row(self.db.conn, TABLE, {
            "zone": zone,
            "starts_at": starts_at,
            "picker": picker,
            "priority": priority,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "pick_wave.created", f"pick_wave:{new_id}", {"zone": zone})
        return new_id

    def get(self, pick_wave_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (pick_wave_id,))
        return rows[0] if rows else None

    def set_priority(self, actor, pick_wave_id, value):
        """Change the priority of a pick wave; returns False when it already had that value."""
        current = self.get(pick_wave_id)
        if current is None:
            raise KeyError(pick_wave_id)
        if current["priority"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"priority": value}, "id = ?", (pick_wave_id,))
        self.audit.record(actor, "pick_wave.priority_changed", f"pick_wave:{pick_wave_id}",
                          {"from": current["priority"], "to": value})
        return True

    def set_starts_at(self, actor, pick_wave_id, value):
        """Change the starts at of a pick wave; returns False when it already had that value."""
        current = self.get(pick_wave_id)
        if current is None:
            raise KeyError(pick_wave_id)
        if current["starts_at"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"starts_at": value}, "id = ?", (pick_wave_id,))
        self.audit.record(actor, "pick_wave.starts_at_changed", f"pick_wave:{pick_wave_id}",
                          {"from": current["starts_at"], "to": value})
        return True

    def set_picker(self, actor, pick_wave_id, value):
        """Change the picker of a pick wave; returns False when it already had that value."""
        current = self.get(pick_wave_id)
        if current is None:
            raise KeyError(pick_wave_id)
        if current["picker"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"picker": value}, "id = ?", (pick_wave_id,))
        self.audit.record(actor, "pick_wave.picker_changed", f"pick_wave:{pick_wave_id}",
                          {"from": current["picker"], "to": value})
        return True

    def archive(self, actor, pick_wave_id, reason):
        """Take a pick wave out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (pick_wave_id,))
        if changed:
            self.audit.record(actor, "pick_wave.archived", f"pick_wave:{pick_wave_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="zone, id", limit=limit)

    def history(self, pick_wave_id):
        """The audit entries about one pick wave, oldest first."""
        return history(self.db, f"pick_wave:{pick_wave_id}")


def count_pick_waves(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_priority(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE priority = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about pick waves were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("pick_wave:%",)
    )[0]
