"""The products we store for our customers."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "products"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class ProductService:
    """Adds, changes and disables products; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, sku, name, weight_g, hazard_class):
        """Add a product; returns its id."""
        if not sku:
            raise ValueError("a sku is required")
        if weight_g < 0:
            raise ValueError("weight g cannot be negative")
        new_id = insert_row(self.db.conn, TABLE, {
            "sku": sku,
            "name": name,
            "weight_g": weight_g,
            "hazard_class": hazard_class,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "product.created", f"product:{new_id}", {"sku": sku})
        return new_id

    def get(self, product_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (product_id,))
        return rows[0] if rows else None

    def set_weight_g(self, actor, product_id, value):
        """Change the weight g of a product; returns False when it already had that value."""
        current = self.get(product_id)
        if current is None:
            raise KeyError(product_id)
        if current["weight_g"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"weight_g": value}, "id = ?", (product_id,))
        self.audit.record(actor, "product.weight_g_changed", f"product:{product_id}",
                          {"from": current["weight_g"], "to": value})
        return True

    def set_hazard_class(self, actor, product_id, value):
        """Change the hazard class of a product; returns False when it already had that value."""
        current = self.get(product_id)
        if current is None:
            raise KeyError(product_id)
        if current["hazard_class"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"hazard_class": value}, "id = ?", (product_id,))
        self.audit.record(actor, "product.hazard_class_changed", f"product:{product_id}",
                          {"from": current["hazard_class"], "to": value})
        return True

    def disable(self, actor, product_id, reason):
        """Take a product out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (product_id,))
        if changed:
            self.audit.record(actor, "product.disabled", f"product:{product_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="sku, id", limit=limit)

    def history(self, product_id):
        """The audit entries about one product, oldest first."""
        return history(self.db, f"product:{product_id}")

    def import_many(self, actor, rows):
        """Add many products at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "product.created", f"product:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_products(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_sku(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE sku = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about products were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("product:%",)
    )[0]
