"""What the staff did, read from the audit trail. Nothing here writes it."""

from harbor.audit.constants import AUDIT_TABLE


def actions_per_person(db, since):
    rows = db.query(
        f"SELECT actor, COUNT(*) AS n FROM {AUDIT_TABLE} WHERE created_at >= ? AND actor != 'system' "
        "GROUP BY actor ORDER BY n DESC, actor",
        (since,),
    )
    return [(row["actor"], row["n"]) for row in rows]


def busiest_hours(db, since):
    rows = db.query(
        "SELECT substr(created_at, 12, 2) AS hour, COUNT(*) AS n FROM audit_log "
        "WHERE created_at >= ? GROUP BY hour ORDER BY hour",
        (since,),
    )
    return {int(row["hour"]): row["n"] for row in rows}


def forced_logouts(db, since):
    """Sessions ended by a lead rather than by their owner."""
    return db.query(
        "SELECT actor, entity, details, created_at FROM audit_log "
        "WHERE action = 'session.forced_logout' AND created_at >= ? ORDER BY id",
        (since,),
    )


def archived_actions(db, actor):
    """The entries of `actor` that were already moved to the archive."""
    return db.query("SELECT * FROM audit_log_archive WHERE actor = ? ORDER BY id", (str(actor),))
