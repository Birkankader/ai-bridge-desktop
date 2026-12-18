"""Teams and their shifts."""

import datetime

from harbor.audit.queries import history
from harbor.db.helpers import insert_row, select_rows, update_rows

TABLE = "teams"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class TeamService:
    """Adds, changes and disables teams; every change is recorded in the audit trail."""

    def __init__(self, db, audit):
        self.db = db
        self.audit = audit

    def create(self, actor, name, shift, lead_user_id, zone):
        """Add a team; returns its id."""
        if not shift:
            raise ValueError("a shift is required")
        cursor = self.db.conn.execute(
            "INSERT INTO teams (name, shift, lead_user_id, zone, active, created_at) "
            "VALUES (?, ?, ?, ?, 1, ?)",
            (name, shift, lead_user_id, zone, _now()),
        )
        new_id = cursor.lastrowid
        self.audit.record(actor, "team.created", f"team:{new_id}", {"name": name})
        return new_id

    def get(self, team_id):
        rows = select_rows(self.db.conn, TABLE, "id = ?", (team_id,))
        return rows[0] if rows else None

    def set_zone(self, actor, team_id, value):
        """Change the zone of a team; returns False when it already had that value."""
        current = self.get(team_id)
        if current is None:
            raise KeyError(team_id)
        if current["zone"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"zone": value}, "id = ?", (team_id,))
        self.audit.record(actor, "team.zone_changed", f"team:{team_id}",
                          {"from": current["zone"], "to": value})
        return True

    def set_name(self, actor, team_id, value):
        """Change the name of a team; returns False when it already had that value."""
        current = self.get(team_id)
        if current is None:
            raise KeyError(team_id)
        if current["name"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"name": value}, "id = ?", (team_id,))
        self.audit.record(actor, "team.name_changed", f"team:{team_id}",
                          {"from": current["name"], "to": value})
        return True

    def set_lead_user_id(self, actor, team_id, value):
        """Change the lead user id of a team; returns False when it already had that value."""
        current = self.get(team_id)
        if current is None:
            raise KeyError(team_id)
        if current["lead_user_id"] == value:
            return False
        update_rows(self.db.conn, TABLE, {"lead_user_id": value}, "id = ?", (team_id,))
        self.audit.record(actor, "team.lead_user_id_changed", f"team:{team_id}",
                          {"from": current["lead_user_id"], "to": value})
        return True

    def disable(self, actor, team_id, reason):
        """Take a team out of use; it stays in the table for the history."""
        changed = self.db.run(f"UPDATE {TABLE} SET active = 0 WHERE id = ? AND active = 1", (team_id,))
        if changed:
            self.audit.record(actor, "team.disabled", f"team:{team_id}", {"reason": reason})
        return bool(changed)

    def list_active(self, limit=200):
        return select_rows(self.db.conn, TABLE, "active = 1", order_by="name, id", limit=limit)

    def history(self, team_id):
        """The audit entries about one team, oldest first."""
        return history(self.db, f"team:{team_id}")

    def last_changed_by(self, team_id):
        """Who changed this team last, and when, read from the audit trail."""
        row = self.db.query_one(
            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",
            (f"team:{team_id}",),
        )
        return dict(row) if row else None


def count_teams(db, active_only=True):
    where = "active = 1" if active_only else "1"
    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]


def find_by_zone(db, value):
    return db.query(f"SELECT * FROM {TABLE} WHERE zone = ? ORDER BY id", (value,))
