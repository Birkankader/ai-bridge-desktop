"""Invoice headers."""

from shop import users


def invoice_header(invoice):
    name = users.get_user_name(invoice["user_id"])
    return f"Invoice #{invoice['number']} for {name}"


def batch_headers(invoices):
    names = users.get_user_names([invoice["user_id"] for invoice in invoices])
    return [f"#{invoice['number']}: {name}" for invoice, name in zip(invoices, names)]
