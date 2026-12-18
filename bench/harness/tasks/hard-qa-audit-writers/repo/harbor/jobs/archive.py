"""Moving old audit entries to the archive table."""

import datetime

from harbor.audit.constants import ARCHIVE_TABLE, AUDIT_TABLE, RETENTION_DAYS
from harbor.audit.sql_templates import ARCHIVE_COPY


def default_cutoff():
    moment = datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=RETENTION_DAYS)
    return moment.isoformat(timespec="seconds")


def copy_to_archive(conn, before):
    """Copy entries older than `before` into the archive, once each; returns how many were copied."""
    return conn.execute(ARCHIVE_COPY, (before,)).rowcount


def archive_and_trim(conn, before=None):
    """Copy old entries to the archive, then remove from the live trail what the archive holds."""
    before = before or default_cutoff()
    copied = copy_to_archive(conn, before)
    removed = conn.execute(
        f"DELETE FROM {AUDIT_TABLE} WHERE created_at < ? AND id IN (SELECT id FROM {ARCHIVE_TABLE})", (before,)
    ).rowcount
    conn.commit()
    return copied, removed


def archive_size(conn):
    return conn.execute(f"SELECT COUNT(*) FROM {ARCHIVE_TABLE}").fetchone()[0]
