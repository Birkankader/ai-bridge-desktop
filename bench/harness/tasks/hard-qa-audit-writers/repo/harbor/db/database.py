"""A thin wrapper around a sqlite3 connection, handed to every service."""

import contextlib
import sqlite3


class Database:
    """Runs SQL on one connection. Services get one of these rather than the raw connection,
    so a test can hand them a database in memory."""

    def __init__(self, conn):
        self.conn = conn

    @classmethod
    def open(cls, path):
        conn = sqlite3.connect(path)
        conn.row_factory = sqlite3.Row
        conn.execute("PRAGMA foreign_keys = ON")
        return cls(conn)

    def run(self, sql, params=()):
        """Execute one statement; returns the number of rows it changed."""
        return self.conn.execute(sql, params).rowcount

    def run_many(self, sql, rows):
        """Execute one statement once per row of parameters; returns the rows changed."""
        return self.conn.executemany(sql, rows).rowcount

    def query(self, sql, params=()):
        return self.conn.execute(sql, params).fetchall()

    def query_one(self, sql, params=()):
        return self.conn.execute(sql, params).fetchone()

    def script(self, sql):
        """Execute several statements separated by semicolons (commits what is pending first)."""
        self.conn.executescript(sql)

    @contextlib.contextmanager
    def transaction(self):
        """Commit when the block ends normally, roll back when it raises."""
        try:
            yield self
        except BaseException:
            self.conn.rollback()
            raise
        else:
            self.conn.commit()

    def close(self):
        self.conn.close()
