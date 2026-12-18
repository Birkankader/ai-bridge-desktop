"""The yard: which trailer stands in which slot."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "yard_slots"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class YardSlotService:
    """Adds, changes and retires yard slots; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, code, trailer, carrier_code, arrived_at):
        """Add a yard slot; returns its id."""
        if not code:
            raise ValueError("a code is required")
        if not trailer:
            raise ValueError("a trailer is required")
        if not carrier_code:
            raise ValueError("a carrier code is required")
        if not arrived_at:
            raise ValueError("a arrived at is required")
        cursor = self.db.conn.execute(
            "INSERT INTO yard_slots (code, trailer, carrier_code, arrived_at, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (code, trailer, carrier_code, arrived_at, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "yard_slot.created", f"yard_slot:{new_id}", {"code": code})
        return new_id

    def get(self, yard_slot_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (yard_slot_id,))
        return rows[0] if rows else None

    def set_carrier_code(self, actor, yard_slot_id, value):
        """Change the carrier code of a yard slot; returns False when it already had that value."""
        current = self.get(yard_slot_id)
        if current is None:
            raise KeyError(yard_slot_id)
        if current["carrier_code"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"carrier_code": value}, "id = ?", (yard_slot_id,))
        self.audit.record(actor, "yard_slot.carrier_code_changed", f"yard_slot:{yard_slot_id}",
                          {"from": current["carrier_code"], "to": value})
        return True

    def set_code(self, actor, yard_slot_id, value):
        """Change the code of a yard slot; returns False when it already had that value."""
        current = self.get(yard_slot_id)
        if current is None:
            raise KeyError(yard_slot_id)
        if current["code"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"code": value}, "id = ?", (yard_slot_id,))
        self.audit.record(actor, "yard_slot.code_changed", f"yard_slot:{yard_slot_id}",
                          {"from": current["code"], "to": value})
        return True

    def set_trailer(self, actor, yard_slot_id, value):
        """Change the trailer of a yard slot; returns False when it already had that value."""
        current = self.get(yard_slot_id)
        if current is None:
            raise KeyError(yard_slot_id)
        if current["trailer"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"trailer": value}, "id = ?", (yard_slot_id,))
        self.audit.record(actor, "yard_slot.trailer_changed", f"yard_slot:{yard_slot_id}",
                          {"from": current["trailer"], "to": value})
        return True

    def retire(self, actor, yard_slot_id, reason):
        """Take a yard slot out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (yard_slot_id,))
        if changed:
            self.audit.record(actor, "yard_slot.retired", f"yard_slot:{yard_slot_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="code, id", limit=limit)

    def history(self, yard_slot_id):
        """The audit entries about one yard slot, oldest first."""
        return history(self.db, f"yard_slot:{yard_slot_id}")

    def last_changed_by(self, yard_slot_id):
        """Who changed this yard slot last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"yard_slot:{yard_slot_id}",),
        )
        return dict(row) if row else None


def count_yard_slots(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_trailer(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE trailer = ? ORDER BY id", (value,))
