"""SQL that more than one module uses."""

from .constants import ARCHIVE_TABLE, AUDIT_TABLE

AUDIT_ENTRY = (
    "INSERT INTO audit_log (actor, action, entity, details, created_at) "
    "VALUES (?, ?, ?, ?, ?)"
)

ARCHIVE_COPY = (
    f"INSERT INTO {ARCHIVE_TABLE} (id, actor, action, entity, details, created_at) "
    f"SELECT id, actor, action, entity, details, created_at FROM {AUDIT_TABLE} "
    "WHERE created_at < ? AND id NOT IN (SELECT id FROM audit_log_archive)"
)

HISTORY = (
    "SELECT id, actor, action, details, created_at FROM audit_log "
    "WHERE entity = ? ORDER BY id"
)

LAST_CHANGE = (
    "SELECT actor, action, created_at FROM audit_log "
    "WHERE entity = ? ORDER BY id DESC LIMIT 1"
)
