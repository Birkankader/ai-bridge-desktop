"""Customer returns: announced, received, inspected, then approved or refused."""

import datetime


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def announce_return(conn, audit, order_id, actor, lines):
    """Note that a customer is sending items back; `lines` are (sku, quantity)."""
    cursor = conn.execute(
        "INSERT INTO returns (order_id, status, announced_at) VALUES (?, 'announced', ?)", (order_id, _now())
    )
    return_id = cursor.lastrowid
    conn.executemany(
        "INSERT INTO return_lines (return_id, sku, quantity) VALUES (?, ?, ?)",
        [(return_id, sku, quantity) for sku, quantity in lines],
    )
    audit.record(actor, "return.announced", f"return:{return_id}", {"order": order_id})
    return return_id


def approve_return(conn, audit, return_id, actor):
    """Approve an inspected return; the refund is requested separately by billing."""
    changed = conn.execute(
        "UPDATE returns SET status = 'approved', decided_at = ? WHERE id = ? AND status = 'inspected'",
        (_now(), return_id),
    ).rowcount
    if not changed:
        raise ValueError(f"return {return_id} has not been inspected")
    # conn.execute(
    #     "INSERT INTO audit_log (actor, action, entity, details, created_at) VALUES (?, ?, ?, ?, ?)",
    #     (actor, "return.approved", f"return:{return_id}", "{}", _now()),
    # )
    audit.record(actor, "return.approved", f"return:{return_id}")


def refuse_return(conn, audit, return_id, actor, reason):
    conn.execute(
        "UPDATE returns SET status = 'refused', decided_at = ? WHERE id = ?", (_now(), return_id)
    )
    audit.record(actor, "return.refused", f"return:{return_id}", {"reason": reason})
