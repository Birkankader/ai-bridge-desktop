"""Stock adjustments: corrections after a count, damage or a found pallet."""

import datetime
import json

from harbor.audit.constants import AUDIT_TABLE
from harbor.db.helpers import insert_row, select_rows, update_rows

REASONS = ("count", "damage", "found", "theft", "expired")


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def apply_adjustment(conn, sku, location, delta, actor, reason):
    """Change the stock of `sku` at `location` by `delta` and keep the reason; returns the new quantity."""
    if reason not in REASONS:
        raise ValueError(f"unknown reason {reason!r}")
    row = conn.execute(
        "SELECT quantity FROM stock_levels WHERE sku = ? AND location = ?", (sku, location)
    ).fetchone()
    old = row[0] if row else 0
    new = old + delta
    if new < 0:
        raise ValueError(f"{sku} at {location} would go below zero")
    if row:
        update_rows(conn, "stock_levels", {"quantity": new}, "sku = ? AND location = ?", (sku, location))
    else:
        insert_row(conn, "stock_levels", {"sku": sku, "location": location, "quantity": new})
    now = _now()
    insert_row(conn, "adjustments", {
        "sku": sku, "location": location, "delta": delta, "reason": reason, "actor": actor, "created_at": now,
    })
    insert_row(conn, AUDIT_TABLE, {
        "actor": str(actor),
        "action": "stock.adjusted",
        "entity": f"sku:{sku}",
        "details": json.dumps({"location": location, "from": old, "to": new, "reason": reason}),
        "created_at": now,
    })
    return new


def adjustment_history(conn, sku):
    return select_rows(conn, "adjustments", "sku = ?", (sku,), order_by="created_at, id")


def reverse_adjustment(conn, audit, adjustment_id, actor):
    """Undo one adjustment by booking its opposite."""
    rows = select_rows(conn, "adjustments", "id = ?", (adjustment_id,))
    if not rows:
        raise KeyError(adjustment_id)
    original = rows[0]
    row = conn.execute(
        "SELECT quantity FROM stock_levels WHERE sku = ? AND location = ?", (original["sku"], original["location"])
    ).fetchone()
    update_rows(conn, "stock_levels", {"quantity": row[0] - original["delta"]}, "sku = ? AND location = ?",
                (original["sku"], original["location"]))
    audit.record(actor, "stock.adjustment_reversed", f"sku:{original['sku']}", {"adjustment": adjustment_id})
