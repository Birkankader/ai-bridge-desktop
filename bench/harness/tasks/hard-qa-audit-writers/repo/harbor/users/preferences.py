"""Personal settings of the staff: language, scanner sounds, theme."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "user_preferences"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class PreferenceService:
    """Adds, changes and archives user preferences; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, user_id, language, scanner_beep, theme):
        """Add a preference; returns its id."""
        if not language:
            raise ValueError("a language is required")
        if scanner_beep < 0:
            raise ValueError("scanner beep cannot be negative")
        if not theme:
            raise ValueError("a theme is required")
        new_id = insert_row(self.db.conn, TABLE, {
            "user_id": user_id,
            "language": language,
            "scanner_beep": scanner_beep,
            "theme": theme,
            "active": 1,
            "created_at": _now(),
        })
        self.audit.record(actor, "preference.created", f"preference:{new_id}", {"user_id": user_id})
        return new_id

    def get(self, preference_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (preference_id,))
        return rows[0] if rows else None

    def set_scanner_beep(self, actor, preference_id, value):
        """Change the scanner beep of a preference; returns False when it already had that value."""
        current = self.get(preference_id)
        if current is None:
            raise KeyError(preference_id)
        if current["scanner_beep"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"scanner_beep": value}, "id = ?", (preference_id,))
        self.audit.record(actor, "preference.scanner_beep_changed", f"preference:{preference_id}",
                          {"from": current["scanner_beep"], "to": value})
        return True

    def set_language(self, actor, preference_id, value):
        """Change the language of a preference; returns False when it already had that value."""
        current = self.get(preference_id)
        if current is None:
            raise KeyError(preference_id)
        if current["language"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"language": value}, "id = ?", (preference_id,))
        self.audit.record(actor, "preference.language_changed", f"preference:{preference_id}",
                          {"from": current["language"], "to": value})
        return True

    def archive(self, actor, preference_id, reason):
        """Take a preference out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (preference_id,))
        if changed:
            self.audit.record(actor, "preference.archived", f"preference:{preference_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="user_id, id", limit=limit)

    def history(self, preference_id):
        """The audit entries about one preference, oldest first."""
        return history(self.db, f"preference:{preference_id}")

    def last_changed_by(self, preference_id):
        """Who changed this preference last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"preference:{preference_id}",),
        )
        return dict(row) if row else None


def count_user_preferences(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_language(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE language = ? ORDER BY id", (value,))
