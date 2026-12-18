"""Role definitions: what a picker, a lead or a manager may do."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "role_definitions"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class RoleDefinitionService:
    """Adds, changes and disables role definitions; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, name, description, can_approve, max_discount_percent):
        """Add a role definition; returns its id."""
        if can_approve < 0:
            raise ValueError("can approve cannot be negative")
        new_id = insert_row(self.db.conn, TABLE, {
            "name": name,
            "description": description,
            "can_approve": can_approve,
            "max_discount_percent": max_discount_percent,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "role_definition.created", f"role_definition:{new_id}", {"name": name})
        return new_id

    def get(self, role_definition_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (role_definition_id,))
        return rows[0] if rows else None

    def set_description(self, actor, role_definition_id, value):
        """Change the description of a role definition; returns False when it already had that value."""
        current = self.get(role_definition_id)
        if current is None:
            raise KeyError(role_definition_id)
        if current["description"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"description": value}, "id = ?", (role_definition_id,))
        self.audit.record(actor, "role_definition.description_changed", f"role_definition:{role_definition_id}",
                          {"from": current["description"], "to": value})
        return True

    def set_can_approve(self, actor, role_definition_id, value):
        """Change the can approve of a role definition; returns False when it already had that value."""
        current = self.get(role_definition_id)
        if current is None:
            raise KeyError(role_definition_id)
        if current["can_approve"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"can_approve": value}, "id = ?", (role_definition_id,))
        self.audit.record(actor, "role_definition.can_approve_changed", f"role_definition:{role_definition_id}",
                          {"from": current["can_approve"], "to": value})
        return True

    def disable(self, actor, role_definition_id, reason):
        """Take a role definition out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (role_definition_id,))
        if changed:
            self.audit.record(actor, "role_definition.disabled", f"role_definition:{role_definition_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="name, id", limit=limit)

    def history(self, role_definition_id):
        """The audit entries about one role definition, oldest first."""
        return history(self.db, f"role_definition:{role_definition_id}")

    def last_changed_by(self, role_definition_id):
        """Who changed this role definition last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"role_definition:{role_definition_id}",),
        )
        return dict(row) if row else None


def count_role_definitions(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_can_approve(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE can_approve = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about role definitions were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("role_definition:%",)
    )[0]
