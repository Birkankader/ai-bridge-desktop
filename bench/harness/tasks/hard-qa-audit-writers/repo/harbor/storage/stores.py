"""The stores of the tables that the jobs clean up."""

from harbor.audit.constants import AUDIT_TABLE


class BaseStore:
    """What every store shares: a connection and the name of its table."""

    table = None

    def __init__(self, conn):
        if self.table is None:
            raise TypeError(f"{type(self).__name__} names no table")
        self.conn = conn

    def _execute(self, sql, params=()):
        return self.conn.execute(sql, params)

    def count(self, where="1", params=()):
        return self._execute(f"SELECT COUNT(*) FROM {self.table} WHERE {where}", params).fetchone()[0]

    def delete_where(self, where, params=()):
        """Delete the rows that match `where`; returns how many went."""
        return self._execute(f"DELETE FROM {self.table} WHERE {where}", params).rowcount

    def oldest(self, column="created_at"):
        row = self._execute(f"SELECT MIN({column}) FROM {self.table}").fetchone()
        return row[0] if row else None


class OrderStore(BaseStore):
    table = "orders"

    def purge_before(self, cutoff):
        """Delete cancelled orders placed before `cutoff` (an ISO date); returns how many went."""
        return self.delete_where("status = 'cancelled' AND placed_at < ?", (cutoff,))

    def open_count(self):
        return self.count("status IN ('open', 'picking', 'packed')")


class SessionStore(BaseStore):
    table = "sessions"

    def purge_before(self, cutoff):
        """Delete sessions that ended before `cutoff`."""
        return self.delete_where("ended_at IS NOT NULL AND ended_at < ?", (cutoff,))


class AuditLogStore(BaseStore):
    table = AUDIT_TABLE

    def purge_before(self, cutoff):
        """Delete the audit entries older than `cutoff` (an ISO time); returns how many went."""
        return self._execute(f"DELETE FROM {self.table} WHERE created_at < ?", (cutoff,)).rowcount

    def entries_for(self, entity):
        return self._execute(f"SELECT * FROM {self.table} WHERE entity = ? ORDER BY id", (entity,)).fetchall()

    def size_by_month(self):
        """{"2026-03": number of entries, ...}"""
        rows = self._execute(
            f"SELECT substr(created_at, 1, 7) AS month, COUNT(*) FROM {self.table} GROUP BY month ORDER BY month"
        ).fetchall()
        return {row[0]: row[1] for row in rows}
