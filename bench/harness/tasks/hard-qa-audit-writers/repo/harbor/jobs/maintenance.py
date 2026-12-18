"""Nightly maintenance of the database."""

NIGHTLY_SCRIPT = """
DELETE FROM sessions WHERE ended_at IS NULL AND started_at < datetime('now', '-2 days');
UPDATE pick_lists SET status = 'stale' WHERE status = 'open' AND created_at < datetime('now', '-7 days');
DELETE FROM audit_log WHERE action = 'scanner.heartbeat';
DELETE FROM webhook_failures WHERE failed_at < datetime('now', '-30 days');
"""

INDEX_SCRIPT = """
DROP INDEX IF EXISTS ix_audit_log_entity;
CREATE INDEX ix_audit_log_entity ON audit_log (entity, id);
DROP INDEX IF EXISTS ix_audit_log_actor;
CREATE INDEX ix_audit_log_actor ON audit_log (actor, created_at);
ANALYZE audit_log;
"""


def nightly_cleanup(conn):
    """Close abandoned sessions, mark stale pick lists and drop noise; runs at 02:00."""
    conn.executescript(NIGHTLY_SCRIPT)


def rebuild_indexes(conn):
    """Build the audit trail's indexes again; the trail grows fastest of all tables."""
    conn.executescript(INDEX_SCRIPT)


def vacuum(conn):
    conn.execute("VACUUM")
