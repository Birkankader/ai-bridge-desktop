"""Credit notes: money we owe a customer back on an invoice."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "credit_notes"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class CreditNoteService:
    """Adds, changes and disables credit notes; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, invoice_id, amount_cents, reason, issued_on):
        """Add a credit note; returns its id."""
        if amount_cents < 0:
            raise ValueError("amount cents cannot be negative")
        if not reason:
            raise ValueError("a reason is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "invoice_id": invoice_id,
            "amount_cents": amount_cents,
            "reason": reason,
            "issued_on": issued_on,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "credit_note.created", f"credit_note:{new_id}", {"invoice_id": invoice_id})
        return new_id

    def get(self, credit_note_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (credit_note_id,))
        return rows[0] if rows else None

    def set_reason(self, actor, credit_note_id, value):
        """Change the reason of a credit note; returns False when it already had that value."""
        current = self.get(credit_note_id)
        if current is None:
            raise KeyError(credit_note_id)
        if current["reason"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"reason": value}, "id = ?", (credit_note_id,))
        self.audit.record(actor, "credit_note.reason_changed", f"credit_note:{credit_note_id}",
                          {"from": current["reason"], "to": value})
        return True

    def set_issued_on(self, actor, credit_note_id, value):
        """Change the issued on of a credit note; returns False when it already had that value."""
        current = self.get(credit_note_id)
        if current is None:
            raise KeyError(credit_note_id)
        if current["issued_on"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"issued_on": value}, "id = ?", (credit_note_id,))
        self.audit.record(actor, "credit_note.issued_on_changed", f"credit_note:{credit_note_id}",
                          {"from": current["issued_on"], "to": value})
        return True

    def set_invoice_id(self, actor, credit_note_id, value):
        """Change the invoice id of a credit note; returns False when it already had that value."""
        current = self.get(credit_note_id)
        if current is None:
            raise KeyError(credit_note_id)
        if current["invoice_id"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"invoice_id": value}, "id = ?", (credit_note_id,))
        self.audit.record(actor, "credit_note.invoice_id_changed", f"credit_note:{credit_note_id}",
                          {"from": current["invoice_id"], "to": value})
        return True

    def disable(self, actor, credit_note_id, reason):
        """Take a credit note out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (credit_note_id,))
        if changed:
            self.audit.record(actor, "credit_note.disabled", f"credit_note:{credit_note_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="invoice_id, id", limit=limit)

    def history(self, credit_note_id):
        """The audit entries about one credit note, oldest first."""
        return history(self.db, f"credit_note:{credit_note_id}")

    def import_many(self, actor, rows):
        """Add many credit notes at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "credit_note.created", f"credit_note:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_credit_notes(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_amount_cents(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE amount_cents = ? ORDER BY id", (value,))
