"""Invoices and statements as plain text, in the customer's locale."""

from ..formatting import format_money, format_percent
from ..locales import use_locale
from .columns import table


def render_invoice(invoice):
    """The invoice as text: header, lines, tax per rate, total and due date."""
    customer = invoice.customer
    with use_locale(customer.locale):
        rows = [
            (line.description, format(line.quantity.normalize(), "f"), format_money(line.unit_price), format_money(line.net()))
            for line in invoice.lines
        ]
        out = [f"Invoice {invoice.number}", f"To: {customer.name}", f"Date: {invoice.issued.isoformat()}", ""]
        out += table(["Item", "Qty", "Unit price", "Amount"], rows, align="lrrr")
        out += ["", f"Subtotal: {format_money(invoice.subtotal())}"]
        for rate, tax in invoice.tax_breakdown().items():
            out.append(f"VAT {format_percent(rate)}: {format_money(tax)}")
        out.append(f"Total: {format_money(invoice.total())}")
        out.append(f"Due: {invoice.due_date().isoformat()}")
    for note in invoice.notes:
        out.append(note)
    return "\n".join(out)


def render_statement(statement):
    """The statement as text: one row per invoice and payment, then the balance due."""
    customer = statement.customer
    with use_locale(customer.locale):
        rows = [
            (entry.day.isoformat(), entry.reference, entry.description, format_money(entry.amount))
            for entry in statement.entries()
        ]
        balance = format_money(statement.balance())
    out = [f"Statement for {customer.name}", ""]
    out += table(list(statement.columns), rows, align="lllr")
    out += ["", f"Balance due: {balance}"]
    return "\n".join(out)
