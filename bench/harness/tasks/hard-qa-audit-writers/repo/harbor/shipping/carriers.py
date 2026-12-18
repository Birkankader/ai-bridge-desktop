"""The carriers we hand parcels to."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "carriers"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class CarrierService:
    """Adds, changes and retires carriers; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, name, code, pickup_time, contact_email):
        """Add a carrier; returns its id."""
        if not contact_email:
            raise ValueError("a contact email is required")
        cursor = self.db.conn.execute(
            "INSERT INTO carriers (name, code, pickup_time, contact_email, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (name, code, pickup_time, contact_email, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "carrier.created", f"carrier:{new_id}", {"name": name})
        return new_id

    def get(self, carrier_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (carrier_id,))
        return rows[0] if rows else None

    def set_pickup_time(self, actor, carrier_id, value):
        """Change the pickup time of a carrier; returns False when it already had that value."""
        current = self.get(carrier_id)
        if current is None:
            raise KeyError(carrier_id)
        if current["pickup_time"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"pickup_time": value}, "id = ?", (carrier_id,))
        self.audit.record(actor, "carrier.pickup_time_changed", f"carrier:{carrier_id}",
                          {"from": current["pickup_time"], "to": value})
        return True

    def set_contact_email(self, actor, carrier_id, value):
        """Change the contact email of a carrier; returns False when it already had that value."""
        current = self.get(carrier_id)
        if current is None:
            raise KeyError(carrier_id)
        if current["contact_email"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"contact_email": value}, "id = ?", (carrier_id,))
        self.audit.record(actor, "carrier.contact_email_changed", f"carrier:{carrier_id}",
                          {"from": current["contact_email"], "to": value})
        return True

    def set_name(self, actor, carrier_id, value):
        """Change the name of a carrier; returns False when it already had that value."""
        current = self.get(carrier_id)
        if current is None:
            raise KeyError(carrier_id)
        if current["name"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"name": value}, "id = ?", (carrier_id,))
        self.audit.record(actor, "carrier.name_changed", f"carrier:{carrier_id}",
                          {"from": current["name"], "to": value})
        return True

    def retire(self, actor, carrier_id, reason):
        """Take a carrier out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (carrier_id,))
        if changed:
            self.audit.record(actor, "carrier.retired", f"carrier:{carrier_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="name, id", limit=limit)

    def history(self, carrier_id):
        """The audit entries about one carrier, oldest first."""
        return history(self.db, f"carrier:{carrier_id}")

    def last_changed_by(self, carrier_id):
        """Who changed this carrier last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"carrier:{carrier_id}",),
        )
        return dict(row) if row else None


def count_carriers(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_pickup_time(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE pickup_time = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about carriers were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("carrier:%",)
    )[0]
