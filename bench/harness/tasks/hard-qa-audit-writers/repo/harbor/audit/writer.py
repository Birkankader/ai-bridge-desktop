"""AuditWriter: the class meant to write the audit trail.

Every entry has an actor (a user id or a job name), an action such as "order.cancelled",
the entity it is about ("order:42"), details as JSON and the time, in UTC.
"""

import datetime
import json

from .constants import AUDIT_TABLE, RETENTION_DAYS


def utc_now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


class AuditWriter:
    """Records changes in the audit trail, on the connection it is given."""

    INSERT_SQL = (
        f"INSERT INTO {AUDIT_TABLE} (actor, action, entity, details, created_at) "
        "VALUES (?, ?, ?, ?, ?)"
    )

    def __init__(self, conn, clock=utc_now):
        self._conn = conn
        self._clock = clock

    def record(self, actor, action, entity, details=None):
        """Record one change; returns the id of the new entry."""
        row = (str(actor), action, entity, json.dumps(details or {}, sort_keys=True), self._clock())
        return self._insert(row)

    def record_many(self, entries):
        """Record several changes at once: an iterable of (actor, action, entity, details)."""
        rows = [
            (str(actor), action, entity, json.dumps(details or {}, sort_keys=True), self._clock())
            for actor, action, entity, details in entries
        ]
        self._conn.executemany(self.INSERT_SQL, rows)
        return len(rows)

    def prune(self, days=RETENTION_DAYS):
        """Delete the entries older than `days` days; returns how many went."""
        cutoff = (datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=days)).isoformat(timespec="seconds")
        return self._conn.execute(f"DELETE FROM {AUDIT_TABLE} WHERE created_at < ?", (cutoff,)).rowcount

    def _insert(self, row):
        return self._conn.execute(self.INSERT_SQL, row).lastrowid
