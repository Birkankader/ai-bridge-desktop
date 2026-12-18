"""Payments received against invoices."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "payments"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class PaymentService:
    """Adds, changes and disables payments; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, invoice_id, amount_cents, method, received_on):
        """Add a payment; returns its id."""
        if invoice_id < 0:
            raise ValueError("invoice id cannot be negative")
        if not method:
            raise ValueError("a method is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "invoice_id": invoice_id,
            "amount_cents": amount_cents,
            "method": method,
            "received_on": received_on,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "payment.created", f"payment:{new_id}", {"invoice_id": invoice_id})
        return new_id

    def get(self, payment_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (payment_id,))
        return rows[0] if rows else None

    def set_method(self, actor, payment_id, value):
        """Change the method of a payment; returns False when it already had that value."""
        current = self.get(payment_id)
        if current is None:
            raise KeyError(payment_id)
        if current["method"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"method": value}, "id = ?", (payment_id,))
        self.audit.record(actor, "payment.method_changed", f"payment:{payment_id}",
                          {"from": current["method"], "to": value})
        return True

    def set_amount_cents(self, actor, payment_id, value):
        """Change the amount cents of a payment; returns False when it already had that value."""
        current = self.get(payment_id)
        if current is None:
            raise KeyError(payment_id)
        if current["amount_cents"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"amount_cents": value}, "id = ?", (payment_id,))
        self.audit.record(actor, "payment.amount_cents_changed", f"payment:{payment_id}",
                          {"from": current["amount_cents"], "to": value})
        return True

    def set_invoice_id(self, actor, payment_id, value):
        """Change the invoice id of a payment; returns False when it already had that value."""
        current = self.get(payment_id)
        if current is None:
            raise KeyError(payment_id)
        if current["invoice_id"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"invoice_id": value}, "id = ?", (payment_id,))
        self.audit.record(actor, "payment.invoice_id_changed", f"payment:{payment_id}",
                          {"from": current["invoice_id"], "to": value})
        return True

    def disable(self, actor, payment_id, reason):
        """Take a payment out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (payment_id,))
        if changed:
            self.audit.record(actor, "payment.disabled", f"payment:{payment_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="invoice_id, id", limit=limit)

    def history(self, payment_id):
        """The audit entries about one payment, oldest first."""
        return history(self.db, f"payment:{payment_id}")

    def last_changed_by(self, payment_id):
        """Who changed this payment last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"payment:{payment_id}",),
        )
        return dict(row) if row else None


def count_payments(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_invoice_id(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE invoice_id = ? ORDER BY id", (value,))
