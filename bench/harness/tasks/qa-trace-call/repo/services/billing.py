"""Invoice workflows."""

from db.invoices import InvoiceRepo

_repo = InvoiceRepo()


def cancel(invoice_id, reason=""):
    """Cancel an unpaid invoice: write an audit line, then drop it."""
    _repo.audit(invoice_id, f"cancelled: {reason}")
    _finalize_cancel([invoice_id])


def _finalize_cancel(invoice_ids):
    _repo.remove(invoice_ids)


def archive(invoice_id):
    """Hide a paid invoice from lists; the row stays."""
    _repo.mark_archived(invoice_id)


def refund(invoice_id):
    return _repo.mark_refunded(invoice_id)
