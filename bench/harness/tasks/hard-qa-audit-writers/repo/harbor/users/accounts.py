"""Staff accounts."""

from harbor.audit.writer import AuditWriter
from harbor.db.helpers import insert_row, update_rows


def create_user(db, audit, actor, username, display_name, role="picker"):
    """Add a staff account; returns its id."""
    user_id = insert_row(db.conn, "users", {"username": username, "display_name": display_name, "active": 1})
    insert_row(db.conn, "user_roles", {"user_id": user_id, "role": role})
    audit.record(actor, "user.created", f"user:{user_id}", {"username": username, "role": role})
    return user_id


def deactivate_user(db, audit, actor, user_id):
    changed = update_rows(db.conn, "users", {"active": 0}, "id = ?", (user_id,))
    if changed:
        audit.record(actor, "user.deactivated", f"user:{user_id}")
    return bool(changed)


def rename_user(db, audit, actor, user_id, display_name):
    old = db.query_one("SELECT display_name FROM users WHERE id = ?", (user_id,))
    if old is None:
        raise KeyError(user_id)
    db.run("UPDATE users SET display_name = ? WHERE id = ?", (display_name, user_id))
    audit.record(actor, "user.renamed", f"user:{user_id}", {"from": old[0], "to": display_name})


def merge_accounts(db, actor, keep_id, drop_id):
    """Fold a duplicate account into the one that stays: its sessions, roles and history move over."""
    with db.transaction():
        db.run("UPDATE sessions SET user_id = ? WHERE user_id = ?", (keep_id, drop_id))
        db.run("UPDATE OR IGNORE user_roles SET user_id = ? WHERE user_id = ?", (keep_id, drop_id))
        db.run("DELETE FROM user_roles WHERE user_id = ?", (drop_id,))
        db.run("UPDATE main.audit_log SET actor = ? WHERE actor = ?", (str(keep_id), str(drop_id)))
        db.run("DELETE FROM users WHERE id = ?", (drop_id,))
    AuditWriter(db.conn).record(actor, "user.merged", f"user:{keep_id}", {"dropped": drop_id})


def roles_of(db, user_id):
    return [row[0] for row in db.query("SELECT role FROM user_roles WHERE user_id = ? ORDER BY role", (user_id,))]
