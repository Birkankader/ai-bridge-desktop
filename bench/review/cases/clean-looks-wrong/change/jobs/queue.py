"""A job queue in SQLite: jobs(id INTEGER PRIMARY KEY, kind TEXT, status TEXT, worker TEXT, priority INTEGER, created_at TEXT).

Status goes queued, running, done. Every worker is a process with a connection of its own."""


def claim(connection, worker):
    """Gives the worker the next queued job's id, or None when nothing waits."""
    while True:
        row = connection.execute(
            "SELECT id FROM jobs WHERE status = 'queued' ORDER BY priority DESC, id LIMIT 1"
        ).fetchone()
        if row is None:
            return None
        # Another worker may have taken the job since: only the update of the one who gets it
        # finds it still queued. The others look for the next job.
        with connection:
            taken = connection.execute(
                "UPDATE jobs SET status = 'running', worker = ? WHERE id = ? AND status = 'queued'",
                (worker, row[0]),
            ).rowcount
        if taken == 1:
            return row[0]


def finish(connection, job_id, worker):
    with connection:
        connection.execute(
            "UPDATE jobs SET status = 'done' WHERE id = ? AND worker = ?", (job_id, worker)
        )
