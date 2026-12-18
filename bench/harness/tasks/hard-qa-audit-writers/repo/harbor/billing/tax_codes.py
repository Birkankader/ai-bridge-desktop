"""Tax codes and their rates, by country."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "tax_codes"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class TaxCodeService:
    """Adds, changes and archives tax codes; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, code, rate_percent, country, description):
        """Add a tax code; returns its id."""
        if rate_percent < 0:
            raise ValueError("rate percent cannot be negative")
        if not description:
            raise ValueError("a description is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "code": code,
            "rate_percent": rate_percent,
            "country": country,
            "description": description,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "tax_code.created", f"tax_code:{new_id}", {"code": code})
        return new_id

    def get(self, tax_code_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (tax_code_id,))
        return rows[0] if rows else None

    def set_description(self, actor, tax_code_id, value):
        """Change the description of a tax code; returns False when it already had that value."""
        current = self.get(tax_code_id)
        if current is None:
            raise KeyError(tax_code_id)
        if current["description"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"description": value}, "id = ?", (tax_code_id,))
        self.audit.record(actor, "tax_code.description_changed", f"tax_code:{tax_code_id}",
                          {"from": current["description"], "to": value})
        return True

    def set_code(self, actor, tax_code_id, value):
        """Change the code of a tax code; returns False when it already had that value."""
        current = self.get(tax_code_id)
        if current is None:
            raise KeyError(tax_code_id)
        if current["code"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"code": value}, "id = ?", (tax_code_id,))
        self.audit.record(actor, "tax_code.code_changed", f"tax_code:{tax_code_id}",
                          {"from": current["code"], "to": value})
        return True

    def set_rate_percent(self, actor, tax_code_id, value):
        """Change the rate percent of a tax code; returns False when it already had that value."""
        current = self.get(tax_code_id)
        if current is None:
            raise KeyError(tax_code_id)
        if current["rate_percent"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"rate_percent": value}, "id = ?", (tax_code_id,))
        self.audit.record(actor, "tax_code.rate_percent_changed", f"tax_code:{tax_code_id}",
                          {"from": current["rate_percent"], "to": value})
        return True

    def archive(self, actor, tax_code_id, reason):
        """Take a tax code out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (tax_code_id,))
        if changed:
            self.audit.record(actor, "tax_code.archived", f"tax_code:{tax_code_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="code, id", limit=limit)

    def history(self, tax_code_id):
        """The audit entries about one tax code, oldest first."""
        return history(self.db, f"tax_code:{tax_code_id}")

    def import_many(self, actor, rows):
        """Add many tax codes at once, from dicts of column values; returns their ids."""
        ids = []
        with self.db.transaction():
            for row in rows:
                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))
            self.audit.record_many((actor, "tax_code.created", f"tax_code:{new_id}", {"bulk": True}) for new_id in ids)
        return ids

    def last_changed_by(self, tax_code_id):
        """Who changed this tax code last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"tax_code:{tax_code_id}",),
        )
        return dict(row) if row else None


def count_tax_codes(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_code(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE code = ? ORDER BY id", (value,))


def changes_today(db):
    """How many audit entries about tax codes were written today."""
    return db.query_one(
        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date('now')", ("tax_code:%",)
    )[0]
