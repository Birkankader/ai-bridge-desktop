"""EDI messages exchanged with retail partners."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "edi_messages"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class EdiMessageService:
    """Adds, changes and disables edi messages; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, partner, message_type, reference, status):
        """Add a edi message; returns its id."""
        if not partner:
            raise ValueError("a partner is required")
        if not reference:
            raise ValueError("a reference is required")
        if not status:
            raise ValueError("a status is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "partner": partner,
            "message_type": message_type,
            "reference": reference,
            "status": status,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "edi_message.created", f"edi_message:{new_id}", {"partner": partner})
        return new_id

    def get(self, edi_message_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (edi_message_id,))
        return rows[0] if rows else None

    def set_status(self, actor, edi_message_id, value):
        """Change the status of a edi message; returns False when it already had that value."""
        current = self.get(edi_message_id)
        if current is None:
            raise KeyError(edi_message_id)
        if current["status"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"status": value}, "id = ?", (edi_message_id,))
        self.audit.record(actor, "edi_message.status_changed", f"edi_message:{edi_message_id}",
                          {"from": current["status"], "to": value})
        return True

    def set_partner(self, actor, edi_message_id, value):
        """Change the partner of a edi message; returns False when it already had that value."""
        current = self.get(edi_message_id)
        if current is None:
            raise KeyError(edi_message_id)
        if current["partner"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"partner": value}, "id = ?", (edi_message_id,))
        self.audit.record(actor, "edi_message.partner_changed", f"edi_message:{edi_message_id}",
                          {"from": current["partner"], "to": value})
        return True

    def disable(self, actor, edi_message_id, reason):
        """Take a edi message out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (edi_message_id,))
        if changed:
            self.audit.record(actor, "edi_message.disabled", f"edi_message:{edi_message_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="partner, id", limit=limit)

    def history(self, edi_message_id):
        """The audit entries about one edi message, oldest first."""
        return history(self.db, f"edi_message:{edi_message_id}")


def count_edi_messages(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_status(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE status = ? ORDER BY id", (value,))
