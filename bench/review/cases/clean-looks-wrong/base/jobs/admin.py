"""What the admin page shows."""


def list_jobs(connection, limit=100):
    return connection.execute(
        "SELECT id, kind, status, worker FROM jobs ORDER BY id DESC LIMIT ?", (limit,)
    ).fetchall()
