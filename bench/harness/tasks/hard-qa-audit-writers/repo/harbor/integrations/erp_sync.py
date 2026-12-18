"""Runs of the synchronisation with the customers' ERP systems."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "erp_sync_runs"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class ErpSyncRunService:
    """Adds, changes and closes erp sync runs; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, system, direction, started_at, records):
        """Add a erp sync run; returns its id."""
        if not direction:
            raise ValueError("a direction is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "system": system,
            "direction": direction,
            "started_at": started_at,
            "records": records,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "erp_sync_run.created", f"erp_sync_run:{new_id}", {"system": system})
        return new_id

    def get(self, erp_sync_run_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (erp_sync_run_id,))
        return rows[0] if rows else None

    def set_system(self, actor, erp_sync_run_id, value):
        """Change the system of a erp sync run; returns False when it already had that value."""
        current = self.get(erp_sync_run_id)
        if current is None:
            raise KeyError(erp_sync_run_id)
        if current["system"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"system": value}, "id = ?", (erp_sync_run_id,))
        self.audit.record(actor, "erp_sync_run.system_changed", f"erp_sync_run:{erp_sync_run_id}",
                          {"from": current["system"], "to": value})
        return True

    def set_direction(self, actor, erp_sync_run_id, value):
        """Change the direction of a erp sync run; returns False when it already had that value."""
        current = self.get(erp_sync_run_id)
        if current is None:
            raise KeyError(erp_sync_run_id)
        if current["direction"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"direction": value}, "id = ?", (erp_sync_run_id,))
        self.audit.record(actor, "erp_sync_run.direction_changed", f"erp_sync_run:{erp_sync_run_id}",
                          {"from": current["direction"], "to": value})
        return True

    def close(self, actor, erp_sync_run_id, reason):
        """Take a erp sync run out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (erp_sync_run_id,))
        if changed:
            self.audit.record(actor, "erp_sync_run.closed", f"erp_sync_run:{erp_sync_run_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="system, id", limit=limit)

    def history(self, erp_sync_run_id):
        """The audit entries about one erp sync run, oldest first."""
        return history(self.db, f"erp_sync_run:{erp_sync_run_id}")

    def last_changed_by(self, erp_sync_run_id):
        """Who changed this erp sync run last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"erp_sync_run:{erp_sync_run_id}",),
        )
        return dict(row) if row else None


def count_erp_sync_runs(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_direction(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE direction = ? ORDER BY id", (value,))
