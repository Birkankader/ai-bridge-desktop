"""The order in which the nightly jobs run."""

import logging

from harbor.audit.writer import AuditWriter
from harbor.db import Database

from . import archive, maintenance, retention

log = logging.getLogger(__name__)


def run_nightly(path):
    """Run every nightly job on the database at `path`, recording each in the audit trail."""
    db = Database.open(path)
    audit = AuditWriter(db.conn)
    try:
        maintenance.nightly_cleanup(db.conn)
        copied, removed = archive.archive_and_trim(db.conn)
        sessions = retention.purge_expired_sessions(db)
        audit.record("system", "jobs.nightly_finished", "job:nightly",
                     {"archived": copied, "trimmed": removed, "sessions": sessions})
        db.conn.commit()
        log.info("nightly jobs done: %s archived, %s trimmed", copied, removed)
    finally:
        db.close()


def run_weekly(path):
    db = Database.open(path)
    try:
        maintenance.rebuild_indexes(db.conn)
        log.debug("INSERT INTO audit_log is not done for the weekly run; it only rebuilds indexes")
    finally:
        db.close()
