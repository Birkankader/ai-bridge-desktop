"""How long data is kept."""

import datetime

from harbor.audit.constants import RETENTION_DAYS

SESSION_DAYS = 90


def _cutoff(days):
    moment = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=days)
    return moment.isoformat(timespec="seconds")


def purge_old_entries(db, days=RETENTION_DAYS):
    """Delete audit entries older than `days` days. Run after the archive job has copied them."""
    return db.run("DELETE FROM audit_log WHERE created_at < ?", (_cutoff(days),))


def purge_expired_sessions(db, days=SESSION_DAYS):
    return db.run("DELETE FROM sessions WHERE ended_at IS NOT NULL AND ended_at < ?", (_cutoff(days),))


def retention_report(db):
    """How much each purge would remove right now, without removing anything."""
    return {
        "audit_log": db.query_one(
            "SELECT COUNT(*) FROM audit_log WHERE created_at < ?", (_cutoff(RETENTION_DAYS),))[0],
        "sessions": db.query_one(
            "SELECT COUNT(*) FROM sessions WHERE ended_at IS NOT NULL AND ended_at < ?", (_cutoff(SESSION_DAYS),))[0],
    }
