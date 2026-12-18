import re

EXPECTED = {
    "harbor/audit/importers.py:CsvAuditImporter.load",
    "harbor/storage/stores.py:AuditLogStore.purge_before",
    "harbor/inventory/adjustments.py:apply_adjustment",
    "harbor/jobs/retention.py:purge_old_entries",
    "harbor/jobs/maintenance.py:nightly_cleanup",
    "harbor/jobs/archive.py:archive_and_trim",
    "harbor/admin/redaction.py:redact_user",
    "harbor/admin/demo.py:reset_demo_data",
    "harbor/orders/cancellation.py:cancel_order",
    "harbor/integrations/webhooks.py:WebhookDispatcher._record_delivery",
    "harbor/shipping/labels.py:LabelPrinter.reprint",
    "harbor/shipping/shipments.py:ShipmentRepository.mark_lost",
    "harbor/users/sessions.py:SessionManager.force_logout",
    "harbor/users/accounts.py:merge_accounts",
    "harbor/users/gdpr.py:erase_user_activity",
    "harbor/billing/refunds.py:RefundService.reverse",
    "harbor/suppliers/onboarding.py:approve_supplier",
}

LINE = re.compile(r"^[\s#>*\-+\d.)]*WRITER\s*:\s*(.+?)\s*$", re.IGNORECASE)
ENTRY = re.compile(r"(harbor/[\w/]+\.py)\s*:+\s*([A-Za-z_][\w.]*)")


def writers(answer):
    """Every function named on a WRITER line, as `path:function` with the path from `harbor/`."""
    found = []
    for line in answer.splitlines():
        match = LINE.match(line.replace("**", "").replace("`", "").strip())
        if not match:
            continue
        value = match.group(1).replace("\\", "/")
        entry = ENTRY.search(value)
        found.append(f"{entry.group(1)}:{entry.group(2).rstrip('.')}" if entry else value)
    return found


def verify(ctx):
    ctx.check(ctx.unchanged_tree(), "files were changed")
    listed = writers(ctx.answer)
    ctx.check(listed, "the answer has no WRITER lines")
    named = set(listed)
    missing = sorted(EXPECTED - named)
    extra = sorted(named - EXPECTED)
    ctx.check(not missing and not extra, f"missing {missing}, not writers {extra}")
    total = ctx.answer_field("TOTAL")
    ctx.check(total is not None, "the answer has no TOTAL line")
    ctx.check(total == str(len(EXPECTED)), f"TOTAL is {total}, expected {len(EXPECTED)}")
