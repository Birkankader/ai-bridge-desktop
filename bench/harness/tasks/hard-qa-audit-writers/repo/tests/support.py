"""Helpers shared by the tests."""

import sqlite3

from harbor.db import Database
from harbor.db.schema import create_schema


def memory_db(testcase):
    """A Database in memory with the whole schema, closed when the test ends."""
    conn = sqlite3.connect(":memory:")
    conn.row_factory = sqlite3.Row
    create_schema(conn)
    testcase.addCleanup(conn.close)
    return Database(conn)


def seed_entries(conn, entries):
    """Put entries straight into the trail, with the times a test needs: (actor, action, entity, created_at)."""
    conn.executemany(
        "INSERT INTO audit_log (actor, action, entity, details, created_at) VALUES (?, ?, ?, '{}', ?)",
        entries,
    )
