"""Invoices for storage and handling."""

import datetime


def _today():
    return datetime.date.today().isoformat()


class InvoiceService:
    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def issue(self, actor, customer_id, lines):
        """Issue an invoice; `lines` are (description, amount_cents). Returns its id."""
        total = sum(amount for _, amount in lines)
        cursor = self.db.conn.execute(
            "INSERT INTO invoices (customer_id, total_cents, status, issued_on) VALUES (?, ?, 'issued', ?)",
            (customer_id, total, _today()),
        )
        invoice_id = cursor.lastrowid
        self.db.run_many(
            "INSERT INTO invoice_lines (invoice_id, description, amount_cents) VALUES (?, ?, ?)",
            [(invoice_id, description, amount) for description, amount in lines],
        )
        self.audit.record(actor, "invoice.issued", f"invoice:{invoice_id}", {"total": total})
        return invoice_id

    def void_invoice(self, actor, invoice_id, reason):
        """Void an issued invoice.

        The invoice stays, with the status 'void', and the reason goes into the trail: the
        AuditWriter runs INSERT INTO audit_log with the action "invoice.voided".
        """
        changed = self.db.run("UPDATE invoices SET status = 'void' WHERE id = ? AND status = 'issued'", (invoice_id,))
        if not changed:
            raise ValueError(f"invoice {invoice_id} cannot be voided")
        self.audit.record(actor, "invoice.voided", f"invoice:{invoice_id}", {"reason": reason})

    def outstanding(self, customer_id):
        return self.db.query(
            "SELECT * FROM invoices WHERE customer_id = ? AND status = 'issued' ORDER BY issued_on, id", (customer_id,)
        )
