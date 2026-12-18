"""Names and limits shared by the audit trail."""

AUDIT_TABLE = "audit_log"
ARCHIVE_TABLE = "audit_log_archive"
LOGIN_ATTEMPTS_TABLE = "audit_login_attempts"

# Entries older than this are copied to the archive and trimmed by the nightly jobs.
RETENTION_DAYS = 400

SYSTEM_ACTOR = "system"
