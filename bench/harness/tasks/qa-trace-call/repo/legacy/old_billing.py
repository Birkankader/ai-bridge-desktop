"""Kept for reference; nothing imports this module any more."""

import warnings


def delete_invoice(invoice_id):
    """Deleted invoices in the 2019 schema. Superseded by services.billing.cancel."""
    warnings.warn("delete_invoice is gone; use services.billing.cancel", DeprecationWarning)
    return None
