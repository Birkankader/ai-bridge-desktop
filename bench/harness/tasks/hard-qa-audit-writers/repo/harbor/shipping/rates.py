"""What each carrier charges, by zone and weight."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "shipping_rates"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class ShippingRateService:
    """Adds, changes and archives shipping rates; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, carrier_code, zone, max_weight_g, price_cents):
        """Add a shipping rate; returns its id."""
        if not carrier_code:
            raise ValueError("a carrier code is required")
        if price_cents < 0:
            raise ValueError("price cents cannot be negative")
        cursor = self.db.conn.execute(
            "INSERT INTO shipping_rates (carrier_code, zone, max_weight_g, price_cents, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (carrier_code, zone, max_weight_g, price_cents, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "shipping_rate.created", f"shipping_rate:{new_id}", {"carrier_code": carrier_code})
        return new_id

    def get(self, shipping_rate_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (shipping_rate_id,))
        return rows[0] if rows else None

    def set_max_weight_g(self, actor, shipping_rate_id, value):
        """Change the max weight g of a shipping rate; returns False when it already had that value."""
        current = self.get(shipping_rate_id)
        if current is None:
            raise KeyError(shipping_rate_id)
        if current["max_weight_g"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"max_weight_g": value}, "id = ?", (shipping_rate_id,))
        self.audit.record(actor, "shipping_rate.max_weight_g_changed", f"shipping_rate:{shipping_rate_id}",
                          {"from": current["max_weight_g"], "to": value})
        return True

    def set_carrier_code(self, actor, shipping_rate_id, value):
        """Change the carrier code of a shipping rate; returns False when it already had that value."""
        current = self.get(shipping_rate_id)
        if current is None:
            raise KeyError(shipping_rate_id)
        if current["carrier_code"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"carrier_code": value}, "id = ?", (shipping_rate_id,))
        self.audit.record(actor, "shipping_rate.carrier_code_changed", f"shipping_rate:{shipping_rate_id}",
                          {"from": current["carrier_code"], "to": value})
        return True

    def set_price_cents(self, actor, shipping_rate_id, value):
        """Change the price cents of a shipping rate; returns False when it already had that value."""
        current = self.get(shipping_rate_id)
        if current is None:
            raise KeyError(shipping_rate_id)
        if current["price_cents"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"price_cents": value}, "id = ?", (shipping_rate_id,))
        self.audit.record(actor, "shipping_rate.price_cents_changed", f"shipping_rate:{shipping_rate_id}",
                          {"from": current["price_cents"], "to": value})
        return True

    def archive(self, actor, shipping_rate_id, reason):
        """Take a shipping rate out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (shipping_rate_id,))
        if changed:
            self.audit.record(actor, "shipping_rate.archived", f"shipping_rate:{shipping_rate_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="carrier_code, id", limit=limit)

    def history(self, shipping_rate_id):
        """The audit entries about one shipping rate, oldest first."""
        return history(self.db, f"shipping_rate:{shipping_rate_id}")


def count_shipping_rates(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_zone(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE zone = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about shipping rates were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("shipping_rate:%",)
    )[0]
