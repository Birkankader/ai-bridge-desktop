"""The people we talk to at each supplier."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "supplier_contacts"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class SupplierContactService:
    """Adds, changes and retires supplier contacts; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, supplier_id, name, email, phone):
        """Add a supplier contact; returns its id."""
        if not email:
            raise ValueError("a email is required")
        if not phone:
            raise ValueError("a phone is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "supplier_id": supplier_id,
            "name": name,
            "email": email,
            "phone": phone,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "supplier_contact.created", f"supplier_contact:{new_id}", {"supplier_id": supplier_id})
        return new_id

    def get(self, supplier_contact_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (supplier_contact_id,))
        return rows[0] if rows else None

    def set_phone(self, actor, supplier_contact_id, value):
        """Change the phone of a supplier contact; returns False when it already had that value."""
        current = self.get(supplier_contact_id)
        if current is None:
            raise KeyError(supplier_contact_id)
        if current["phone"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"phone": value}, "id = ?", (supplier_contact_id,))
        self.audit.record(actor, "supplier_contact.phone_changed", f"supplier_contact:{supplier_contact_id}",
                          {"from": current["phone"], "to": value})
        return True

    def set_email(self, actor, supplier_contact_id, value):
        """Change the email of a supplier contact; returns False when it already had that value."""
        current = self.get(supplier_contact_id)
        if current is None:
            raise KeyError(supplier_contact_id)
        if current["email"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"email": value}, "id = ?", (supplier_contact_id,))
        self.audit.record(actor, "supplier_contact.email_changed", f"supplier_contact:{supplier_contact_id}",
                          {"from": current["email"], "to": value})
        return True

    def set_name(self, actor, supplier_contact_id, value):
        """Change the name of a supplier contact; returns False when it already had that value."""
        current = self.get(supplier_contact_id)
        if current is None:
            raise KeyError(supplier_contact_id)
        if current["name"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"name": value}, "id = ?", (supplier_contact_id,))
        self.audit.record(actor, "supplier_contact.name_changed", f"supplier_contact:{supplier_contact_id}",
                          {"from": current["name"], "to": value})
        return True

    def retire(self, actor, supplier_contact_id, reason):
        """Take a supplier contact out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (supplier_contact_id,))
        if changed:
            self.audit.record(actor, "supplier_contact.retired", f"supplier_contact:{supplier_contact_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="supplier_id, id", limit=limit)

    def history(self, supplier_contact_id):
        """The audit entries about one supplier contact, oldest first."""
        return history(self.db, f"supplier_contact:{supplier_contact_id}")

    def import_many(self, actor, rows):
        """Add many supplier contacts at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "supplier_contact.created", f"supplier_contact:{new_id}", {"bulk": True}) for new_id in ids)
        return ids


def count_supplier_contacts(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_name(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE name = ? ORDER BY id", (value,))
