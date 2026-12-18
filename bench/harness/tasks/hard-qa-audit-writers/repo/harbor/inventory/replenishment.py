"""Replenishment rules: when a pick face is refilled from the reserve."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "replenishment_rules"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class ReplenishmentRuleService:
    """Adds, changes and disables replenishment rules; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, sku, location, min_quantity, max_quantity):
        """Add a replenishment rule; returns its id."""
        if max_quantity < 0:
            raise ValueError("max quantity cannot be negative")
        new_id = insert_row(self.db.conn, TABLE, {
            "sku": sku,
            "location": location,
            "min_quantity": min_quantity,
            "max_quantity": max_quantity,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "replenishment_rule.created", f"replenishment_rule:{new_id}", {"sku": sku})
        return new_id

    def get(self, replenishment_rule_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (replenishment_rule_id,))
        return rows[0] if rows else None

    def set_sku(self, actor, replenishment_rule_id, value):
        """Change the sku of a replenishment rule; returns False when it already had that value."""
        current = self.get(replenishment_rule_id)
        if current is None:
            raise KeyError(replenishment_rule_id)
        if current["sku"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"sku": value}, "id = ?", (replenishment_rule_id,))
        self.audit.record(actor, "replenishment_rule.sku_changed", f"replenishment_rule:{replenishment_rule_id}",
                          {"from": current["sku"], "to": value})
        return True

    def set_location(self, actor, replenishment_rule_id, value):
        """Change the location of a replenishment rule; returns False when it already had that value."""
        current = self.get(replenishment_rule_id)
        if current is None:
            raise KeyError(replenishment_rule_id)
        if current["location"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"location": value}, "id = ?", (replenishment_rule_id,))
        self.audit.record(actor, "replenishment_rule.location_changed", f"replenishment_rule:{replenishment_rule_id}",
                          {"from": current["location"], "to": value})
        return True

    def set_min_quantity(self, actor, replenishment_rule_id, value):
        """Change the min quantity of a replenishment rule; returns False when it already had that value."""
        current = self.get(replenishment_rule_id)
        if current is None:
            raise KeyError(replenishment_rule_id)
        if current["min_quantity"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"min_quantity": value}, "id = ?", (replenishment_rule_id,))
        self.audit.record(actor, "replenishment_rule.min_quantity_changed", f"replenishment_rule:{replenishment_rule_id}",
                          {"from": current["min_quantity"], "to": value})
        return True

    def disable(self, actor, replenishment_rule_id, reason):
        """Take a replenishment rule out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (replenishment_rule_id,))
        if changed:
            self.audit.record(actor, "replenishment_rule.disabled", f"replenishment_rule:{replenishment_rule_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="sku, id", limit=limit)

    def history(self, replenishment_rule_id):
        """The audit entries about one replenishment rule, oldest first."""
        return history(self.db, f"replenishment_rule:{replenishment_rule_id}")

    def import_many(self, actor, rows):
        """Add many replenishment rules at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "replenishment_rule.created", f"replenishment_rule:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_replenishment_rules(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_min_quantity(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE min_quantity = ? ORDER BY id", (value,))
