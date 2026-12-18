"""Cancelling orders before they leave the building."""

import datetime
import json

from harbor.audit import sql_templates

CANCELLABLE = ("open", "picking", "packed")


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def can_cancel(conn, order_id):
    row = conn.execute("SELECT status FROM orders WHERE id = ?", (order_id,)).fetchone()
    return row is not None and row[0] in CANCELLABLE


def cancel_order(conn, order_id, actor, reason):
    """Cancel an order and release its picks; returns False when it is too late to cancel."""
    if not can_cancel(conn, order_id):
        return False
    now = _now()
    conn.execute("UPDATE orders SET status = 'cancelled', cancelled_at = ? WHERE id = ?", (now, order_id))
    conn.execute("UPDATE pick_lists SET status = 'released' WHERE order_id = ? AND status != 'done'", (order_id,))
    conn.execute(
        sql_templates.AUDIT_ENTRY,
        (str(actor), "order.cancelled", f"order:{order_id}", json.dumps({"reason": reason}), now),
    )
    return True


def cancellations_since(conn, since):
    """Orders cancelled since `since`, with who cancelled them, read from the trail."""
    return conn.execute(
        "SELECT o.id, o.number, a.actor, a.created_at FROM orders o "
        "JOIN audit_log a ON a.entity = 'order:' || o.id AND a.action = 'order.cancelled' "
        "WHERE o.cancelled_at >= ? ORDER BY o.cancelled_at",
        (since,),
    ).fetchall()
