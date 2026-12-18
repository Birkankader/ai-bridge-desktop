"""Forklifts, reach trucks and scanners, and when each is due for service."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "equipment"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class EquipmentService:
    """Adds, changes and closes equipment; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, kind, serial, zone, next_service_on):
        """Add a equipment item; returns its id."""
        if not kind:
            raise ValueError("a kind is required")
        if not serial:
            raise ValueError("a serial is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "kind": kind,
            "serial": serial,
            "zone": zone,
            "next_service_on": next_service_on,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "equipment_item.created", f"equipment_item:{new_id}", {"kind": kind})
        return new_id

    def get(self, equipment_item_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (equipment_item_id,))
        return rows[0] if rows else None

    def set_next_service_on(self, actor, equipment_item_id, value):
        """Change the next service on of a equipment item; returns False when it already had that value."""
        current = self.get(equipment_item_id)
        if current is None:
            raise KeyError(equipment_item_id)
        if current["next_service_on"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"next_service_on": value}, "id = ?", (equipment_item_id,))
        self.audit.record(actor, "equipment_item.next_service_on_changed", f"equipment_item:{equipment_item_id}",
                          {"from": current["next_service_on"], "to": value})
        return True

    def set_zone(self, actor, equipment_item_id, value):
        """Change the zone of a equipment item; returns False when it already had that value."""
        current = self.get(equipment_item_id)
        if current is None:
            raise KeyError(equipment_item_id)
        if current["zone"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"zone": value}, "id = ?", (equipment_item_id,))
        self.audit.record(actor, "equipment_item.zone_changed", f"equipment_item:{equipment_item_id}",
                          {"from": current["zone"], "to": value})
        return True

    def close(self, actor, equipment_item_id, reason):
        """Take a equipment item out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (equipment_item_id,))
        if changed:
            self.audit.record(actor, "equipment_item.closed", f"equipment_item:{equipment_item_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="kind, id", limit=limit)

    def history(self, equipment_item_id):
        """The audit entries about one equipment item, oldest first."""
        return history(self.db, f"equipment_item:{equipment_item_id}")

    def last_changed_by(self, equipment_item_id):
        """Who changed this equipment item last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"equipment_item:{equipment_item_id}",),
        )
        return dict(row) if row else None


def count_equipment(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_kind(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE kind = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about equipment were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("equipment_item:%",)
    )[0]
