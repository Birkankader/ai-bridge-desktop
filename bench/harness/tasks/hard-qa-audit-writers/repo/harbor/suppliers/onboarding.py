"""Taking on a new supplier: registered, checked, then approved or suspended."""

import datetime
import json

from harbor.audit.constants import AUDIT_TABLE as TABLE
from harbor.db.helpers import insert_row, update_rows

SUPPLIER_TABLE = "suppliers"
CHECK_TABLE = "supplier_checks"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def register_supplier(conn, audit, actor, name, country):
    supplier_id = insert_row(conn, SUPPLIER_TABLE, {
        "name": name, "country": country, "status": "registered", "created_at": _now(),
    })
    audit.record(actor, "supplier.registered", f"supplier:{supplier_id}", {"name": name})
    return supplier_id


def record_check(conn, audit, actor, supplier_id, check, passed):
    insert_row(conn, CHECK_TABLE, {
        "supplier_id": supplier_id, "check_name": check, "passed": int(passed), "checked_at": _now(),
    })
    audit.record(actor, "supplier.checked", f"supplier:{supplier_id}", {"check": check, "passed": passed})


def approve_supplier(conn, actor, supplier_id):
    """Approve a supplier whose checks all passed; returns False when one did not."""
    failed = conn.execute(
        f"SELECT COUNT(*) FROM {CHECK_TABLE} WHERE supplier_id = ? AND passed = 0", (supplier_id,)
    ).fetchone()[0]
    if failed:
        return False
    now = _now()
    update_rows(conn, SUPPLIER_TABLE, {"status": "approved", "approved_at": now}, "id = ?", (supplier_id,))
    insert_row(conn, TABLE, {
        "actor": str(actor),
        "action": "supplier.approved",
        "entity": f"supplier:{supplier_id}",
        "details": json.dumps({}),
        "created_at": now,
    })
    return True


def suspend_supplier(conn, audit, actor, supplier_id, reason):
    update_rows(conn, SUPPLIER_TABLE, {"status": "suspended"}, "id = ?", (supplier_id,))
    audit.record(actor, "supplier.suspended", f"supplier:{supplier_id}", {"reason": reason})
