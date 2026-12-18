"""The shared repository base: one table per subclass."""

_CONNECTION = None


def connection():
    return _CONNECTION


class Repo:
    table = None

    def execute(self, sql, params=()):
        conn = connection()
        if conn is None:
            return 0
        return conn.execute(sql, params).rowcount

    def remove(self, ids):
        """Remove rows by id; returns how many went."""
        if not ids:
            return 0
        return self._purge_rows(ids)

    def _purge_rows(self, ids):
        marks = ", ".join("?" for _ in ids)
        return self.execute(f"DELETE FROM {self.table} WHERE id IN ({marks})", tuple(ids))
