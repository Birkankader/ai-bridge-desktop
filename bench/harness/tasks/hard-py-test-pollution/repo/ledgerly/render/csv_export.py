"""Invoices as CSV for the accountant's software: plain decimals, no symbols, no grouping."""

import csv
import io

HEADER = ("number", "issued", "customer_id", "currency", "net", "tax", "total", "due")


def invoices_to_csv(invoices):
    """CSV text with a header and one row per invoice, in the order given; lines end in \\n."""
    buffer = io.StringIO()
    writer = csv.writer(buffer, lineterminator="\n")
    writer.writerow(HEADER)
    for invoice in invoices:
        writer.writerow((
            invoice.number,
            invoice.issued.isoformat(),
            invoice.customer.id,
            invoice.currency,
            str(invoice.subtotal().amount),
            str(invoice.tax_total().amount),
            str(invoice.total().amount),
            invoice.due_date().isoformat(),
        ))
    return buffer.getvalue()
