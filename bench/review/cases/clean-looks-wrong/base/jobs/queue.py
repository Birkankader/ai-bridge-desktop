"""A job queue in SQLite: jobs(id INTEGER PRIMARY KEY, kind TEXT, status TEXT, worker TEXT, priority INTEGER, created_at TEXT).

Status goes queued, running, done. Every worker is a process with a connection of its own."""

import threading

_lock = threading.Lock()


def claim(connection, worker):
    """Gives the worker the next queued job's id, or None when nothing waits."""
    with _lock, connection:
        row = connection.execute(
            "SELECT id FROM jobs WHERE status = 'queued' ORDER BY priority DESC, id LIMIT 1"
        ).fetchone()
        if row is None:
            return None
        connection.execute(
            "UPDATE jobs SET status = 'running', worker = ? WHERE id = ?", (worker, row[0])
        )
        return row[0]


def finish(connection, job_id, worker):
    with connection:
        connection.execute(
            "UPDATE jobs SET status = 'done' WHERE id = ? AND worker = ?", (job_id, worker)
        )
