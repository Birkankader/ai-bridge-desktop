"""Product categories, which decide where a product may be stored."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "categories"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class CategoryService:
    """Adds, changes and retires categories; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, name, parent_id, storage_class):
        """Add a category; returns its id."""
        new_id = insert_row(self.db.conn, TABLE, {
            "name": name,
            "parent_id": parent_id,
            "storage_class": storage_class,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "category.created", f"category:{new_id}", {"name": name})
        return new_id

    def get(self, category_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (category_id,))
        return rows[0] if rows else None

    def set_parent_id(self, actor, category_id, value):
        """Change the parent id of a category; returns False when it already had that value."""
        current = self.get(category_id)
        if current is None:
            raise KeyError(category_id)
        if current["parent_id"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"parent_id": value}, "id = ?", (category_id,))
        self.audit.record(actor, "category.parent_id_changed", f"category:{category_id}",
                          {"from": current["parent_id"], "to": value})
        return True

    def set_storage_class(self, actor, category_id, value):
        """Change the storage class of a category; returns False when it already had that value."""
        current = self.get(category_id)
        if current is None:
            raise KeyError(category_id)
        if current["storage_class"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"storage_class": value}, "id = ?", (category_id,))
        self.audit.record(actor, "category.storage_class_changed", f"category:{category_id}",
                          {"from": current["storage_class"], "to": value})
        return True

    def set_name(self, actor, category_id, value):
        """Change the name of a category; returns False when it already had that value."""
        current = self.get(category_id)
        if current is None:
            raise KeyError(category_id)
        if current["name"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"name": value}, "id = ?", (category_id,))
        self.audit.record(actor, "category.name_changed", f"category:{category_id}",
                          {"from": current["name"], "to": value})
        return True

    def retire(self, actor, category_id, reason):
        """Take a category out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (category_id,))
        if changed:
            self.audit.record(actor, "category.retired", f"category:{category_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="name, id", limit=limit)

    def history(self, category_id):
        """The audit entries about one category, oldest first."""
        return history(self.db, f"category:{category_id}")

    def last_changed_by(self, category_id):
        """Who changed this category last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"category:{category_id}",),
        )
        return dict(row) if row else None


def count_categories(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_storage_class(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE storage_class = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about categories were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("category:%",)
    )[0]
