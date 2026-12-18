"""Invoice rows."""

from db.base import Repo


class InvoiceRepo(Repo):
    table = "invoices"

    def audit(self, invoice_id, text):
        return self.execute("INSERT INTO invoice_audit (invoice_id, text) VALUES (?, ?)", (invoice_id, text))

    def mark_archived(self, invoice_id):
        return self.execute("UPDATE invoices SET archived = 1 WHERE id = ?", (invoice_id,))

    def mark_refunded(self, invoice_id):
        return self.execute("UPDATE invoices SET status = 'refunded' WHERE id = ?", (invoice_id,))
