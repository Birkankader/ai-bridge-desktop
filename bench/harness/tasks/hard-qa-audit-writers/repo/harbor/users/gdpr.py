"""Data protection requests from staff: what we hold about them, and erasing it."""

import json

from harbor.audit.queries import entities_touched


def export_user_activity(db, user_id, since="2000-01-01"):
    """Everything the audit trail holds about what `user_id` did, as JSON text."""
    rows = db.query(
        "SELECT action, entity, details, created_at FROM audit_log WHERE actor = ? AND created_at >= ? ORDER BY id",
        (str(user_id), since),
    )
    return json.dumps({
        "user": user_id,
        "entities": entities_touched(db, str(user_id), since),
        "entries": [dict(row) for row in rows],
    }, indent=2)


def erase_user_activity(conn, user_ids):
    """Remove the audit entries of people who left and asked to be forgotten; returns how many went."""
    cursor = conn.executemany("DELETE FROM audit_log WHERE actor = ?", [(str(user_id),) for user_id in user_ids])
    return cursor.rowcount
