"""Questions asked of the audit trail. Nothing here changes it."""

from .constants import AUDIT_TABLE
from .sql_templates import HISTORY, LAST_CHANGE


def history(db, entity):
    """Every entry about `entity` ("order:42"), oldest first."""
    return db.query(HISTORY, (entity,))


def last_change(db, entity):
    """The newest entry about `entity`, or None."""
    return db.query_one(LAST_CHANGE, (entity,))


def recent_actions(db, limit=50, action=None):
    """The newest entries, newest first; only those with `action` when it is given."""
    if action is None:
        return db.query(f"SELECT * FROM {AUDIT_TABLE} ORDER BY id DESC LIMIT ?", (limit,))
    return db.query(f"SELECT * FROM {AUDIT_TABLE} WHERE action = ? ORDER BY id DESC LIMIT ?", (action, limit))


def legacy_writes(db):
    """Entries the old warehouse system wrote, which used the SQL verb as the action."""
    return db.query(
        "SELECT * FROM audit_log WHERE action IN ('INSERT', 'UPDATE', 'DELETE') ORDER BY id"
    )


def count_by_actor(db, since):
    """{actor: number of entries} since the ISO time `since`."""
    rows = db.query(
        "SELECT actor, COUNT(*) AS n FROM audit_log WHERE created_at >= ? GROUP BY actor ORDER BY actor",
        (since,),
    )
    return {row["actor"]: row["n"] for row in rows}


def entities_touched(db, actor, since):
    """The entities `actor` changed since `since`, each once, in the order of their first entry."""
    rows = db.query(
        "SELECT entity, MIN(id) AS first FROM audit_log WHERE actor = ? AND created_at >= ? "
        "GROUP BY entity ORDER BY first",
        (actor, since),
    )
    return [row["entity"] for row in rows]
