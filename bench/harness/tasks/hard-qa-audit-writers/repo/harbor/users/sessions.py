"""Login sessions of the warehouse staff on scanners and desks."""

import datetime
import json
import secrets

from harbor.audit.constants import AUDIT_TABLE


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class SessionManager:
    def __init__(self, conn, audit):
        self.conn = conn
        self.audit = audit

    def start(self, user_id, device):
        """Open a session for `user_id` on `device`; returns its token."""
        token = secrets.token_hex(16)
        self.conn.execute(
            "INSERT INTO sessions (token, user_id, device, started_at) VALUES (?, ?, ?, ?)",
            (token, user_id, device, _now()),
        )
        self.audit.record(user_id, "session.started", f"user:{user_id}", {"device": device})
        return token

    def end(self, token):
        row = self.conn.execute("SELECT user_id FROM sessions WHERE token = ?", (token,)).fetchone()
        if row is None:
            return False
        self.conn.execute("UPDATE sessions SET ended_at = ? WHERE token = ?", (_now(), token))
        self.audit.record(row[0], "session.ended", f"user:{row[0]}")
        return True

    def force_logout(self, user_id, actor, reason):
        """End every open session of `user_id` at once, for example when a scanner is lost."""
        now = _now()
        ended = self.conn.execute(
            "UPDATE sessions SET ended_at = ? WHERE user_id = ? AND ended_at IS NULL", (now, user_id)
        ).rowcount
        self.conn.execute(
            f"INSERT INTO {AUDIT_TABLE} (actor, action, entity, details, created_at) VALUES (?, ?, ?, ?, ?)",
            (str(actor), "session.forced_logout", f"user:{user_id}", json.dumps({"ended": ended, "reason": reason}), now),
        )
        return ended

    def active(self, user_id):
        return self.conn.execute(
            "SELECT token, device, started_at FROM sessions WHERE user_id = ? AND ended_at IS NULL ORDER BY started_at",
            (user_id,),
        ).fetchall()
