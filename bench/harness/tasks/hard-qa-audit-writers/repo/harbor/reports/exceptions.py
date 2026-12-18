"""Exceptions the office follows up every morning."""

import datetime


def _days_ago(days):
    return (datetime.date.today() - datetime.timedelta(days=days)).isoformat()


def lost_shipments(db, days=14):
    return db.query(
        "SELECT * FROM shipments WHERE status = 'lost' AND shipped_at >= ? ORDER BY shipped_at", (_days_ago(days),)
    )


def long_holds(db, days=3):
    return db.query(
        "SELECT * FROM order_holds WHERE active = 1 AND created_at < ? ORDER BY created_at", (_days_ago(days),)
    )


def reprinted_labels(db, threshold=2):
    """Labels printed more than `threshold` extra times: usually a printer that needs a look."""
    return db.query("SELECT * FROM labels WHERE reprints > ? ORDER BY reprints DESC, id", (threshold,))


def failed_webhooks(db, days=1):
    return db.query(
        "SELECT subscription_id, event, COUNT(*) AS n FROM webhook_failures WHERE failed_at >= ? "
        "GROUP BY subscription_id, event ORDER BY n DESC",
        (_days_ago(days),),
    )
