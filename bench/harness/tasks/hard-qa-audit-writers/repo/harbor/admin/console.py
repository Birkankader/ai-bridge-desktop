"""The admin console's commands, each a method; the HTTP layer maps buttons onto them."""

from harbor.audit.queries import history, recent_actions
from harbor.users import accounts, gdpr

from .redaction import redact_user, redaction_preview


class AdminConsole:
    def __init__(self, db, audit, operator):
        self.db = db
        self.audit = audit
        self.operator = operator

    def recent(self, limit=20):
        return [dict(row) for row in recent_actions(self.db, limit)]

    def entity_history(self, entity):
        return [dict(row) for row in history(self.db, entity)]

    def preview_redaction(self, user_id):
        return [dict(row) for row in redaction_preview(self.db, user_id)]

    def redact(self, user_id):
        """Redact a person's entries, then note who did it."""
        changed = redact_user(self.db, user_id)
        self.audit.record(self.operator, "audit.redacted", f"user:{user_id}", {"entries": changed})
        self.db.conn.commit()
        return changed

    def forget(self, user_ids):
        removed = gdpr.erase_user_activity(self.db.conn, user_ids)
        self.audit.record(self.operator, "audit.erased", "users:" + ",".join(map(str, user_ids)), {"entries": removed})
        self.db.conn.commit()
        return removed

    def deactivate(self, user_id):
        return accounts.deactivate_user(self.db, self.audit, self.operator, user_id)
