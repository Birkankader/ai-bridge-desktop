"""HTTP handlers. Each takes a request dict and returns (status, body)."""

from services import billing, customers


def handle_cancel_invoice(request):
    invoice_id = int(request["params"]["id"])
    billing.cancel(invoice_id, reason=request.get("body", {}).get("reason", ""))
    return 204, None


def handle_archive_invoice(request):
    billing.archive(int(request["params"]["id"]))
    return 204, None


def handle_refund(request):
    amount = billing.refund(int(request["params"]["id"]))
    return 200, {"refunded": amount}


def handle_delete_customer(request):
    customers.forget(int(request["params"]["id"]))
    return 204, None
