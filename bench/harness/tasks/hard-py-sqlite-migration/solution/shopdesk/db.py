"""Opening the database."""

import sqlite3

from . import names


def connect(path):
    """A connection to the database at `path` (":memory:" for a database in memory).

    Rows come back as sqlite3.Row, foreign keys are enforced, and SQL can call
    display_name(given_name, family_name), the same function the app uses (shopdesk.names).
    """
    conn = sqlite3.connect(path)
    conn.row_factory = sqlite3.Row
    conn.execute("PRAGMA foreign_keys = ON")
    conn.create_function("display_name", 2, names.display_name, deterministic=True)
    return conn
