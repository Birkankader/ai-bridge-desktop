"""Removing personal details from the audit trail while keeping the entries themselves."""

REDACTED = '{"redacted": true}'


def redaction_preview(db, user_id):
    """The entries `redact_user` would change, so support can show them before going ahead."""
    return db.query(
        "SELECT id, action, entity, created_at FROM audit_log WHERE actor = ? AND details != ? ORDER BY id",
        (str(user_id), REDACTED),
    )


def redact_user(db, user_id):
    """Blank the details of every entry `user_id` made; the actions and times stay."""
    return db.run(
        """
        update audit_log
           set details = ?
         where actor = ?
           and details != ?
        """,
        (REDACTED, str(user_id), REDACTED),
    )
