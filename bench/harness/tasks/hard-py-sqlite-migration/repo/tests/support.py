"""Helpers shared by the tests."""

from shopdesk import db, migrate


def fresh_db(testcase):
    """A database in memory with every migration applied, closed when the test ends."""
    conn = db.connect(":memory:")
    migrate.migrate(conn)
    testcase.addCleanup(conn.close)
    return conn
