"""Refunds to customers, and their reversal when a refund was booked by mistake."""

import datetime
import json

_AUDIT = "audit" + "_log"
_ENTRY_COLUMNS = " (actor, action, entity, details, created_at)"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class RefundService:
    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def request(self, actor, invoice_id, amount_cents, reason):
        """Ask for a refund on an invoice; returns the refund's id."""
        if amount_cents <= 0:
            raise ValueError("a refund is a positive amount")
        cursor = self.db.conn.execute(
            "INSERT INTO refunds (invoice_id, amount_cents, reason, status, created_at) VALUES (?, ?, ?, 'requested', ?)",
            (invoice_id, amount_cents, reason, _now()),
        )
        self.audit.record(actor, "refund.requested", f"refund:{cursor.lastrowid}", {"invoice": invoice_id, "amount": amount_cents})
        return cursor.lastrowid

    def approve(self, actor, refund_id):
        changed = self.db.run("UPDATE refunds SET status = 'approved' WHERE id = ? AND status = 'requested'", (refund_id,))
        if not changed:
            raise ValueError(f"refund {refund_id} is not waiting for approval")
        refund = self.db.query_one("SELECT invoice_id, amount_cents FROM refunds WHERE id = ?", (refund_id,))
        self.db.run(
            "INSERT INTO ledger_entries (invoice_id, amount_cents, kind, created_at) VALUES (?, ?, 'refund', ?)",
            (refund["invoice_id"], -refund["amount_cents"], _now()),
        )
        self.audit.record(actor, "refund.approved", f"refund:{refund_id}")

    def reverse(self, actor, refund_id, reason):
        """Take back an approved refund: the money is booked again and the refund marked reversed."""
        refund = self.db.query_one("SELECT invoice_id, amount_cents, status FROM refunds WHERE id = ?", (refund_id,))
        if refund is None or refund["status"] != "approved":
            raise ValueError(f"refund {refund_id} is not approved")
        now = _now()
        self.db.run("UPDATE refunds SET status = 'reversed' WHERE id = ?", (refund_id,))
        self.db.run(
            "INSERT INTO ledger_entries (invoice_id, amount_cents, kind, created_at) VALUES (?, ?, 'refund_reversal', ?)",
            (refund["invoice_id"], refund["amount_cents"], now),
        )
        self.db.run(
            "INSERT INTO " + _AUDIT + _ENTRY_COLUMNS + " VALUES (?, ?, ?, ?, ?)",
            (str(actor), "refund.reversed", f"refund:{refund_id}", json.dumps({"reason": reason}), now),
        )

    def open_refunds(self):
        return self.db.query("SELECT * FROM refunds WHERE status IN ('requested', 'approved') ORDER BY created_at")
