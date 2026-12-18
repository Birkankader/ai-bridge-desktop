"""Failed logins and the lock-out after too many of them."""

import datetime

from harbor.audit.constants import LOGIN_ATTEMPTS_TABLE

MAX_FAILURES = 5
WINDOW_MINUTES = 15


def _now():
    return datetime.datetime.now(datetime.timezone.utc)


def record_failed_login(conn, username, address):
    """Note a failed login; the table is kept apart from the audit trail on purpose."""
    conn.execute(
        "INSERT INTO audit_login_attempts (username, address, attempted_at) VALUES (?, ?, ?)",
        (username, address, _now().isoformat(timespec="seconds")),
    )


def clear_failed_logins(conn, username):
    """Forget the failures of `username` after a successful login."""
    conn.execute(f"DELETE FROM {LOGIN_ATTEMPTS_TABLE} WHERE username = ?", (username,))


def is_locked(conn, username):
    since = (_now() - datetime.timedelta(minutes=WINDOW_MINUTES)).isoformat(timespec="seconds")
    count = conn.execute(
        "SELECT COUNT(*) FROM audit_login_attempts WHERE username = ? AND attempted_at >= ?", (username, since)
    ).fetchone()[0]
    return count >= MAX_FAILURES
