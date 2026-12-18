"""Throughput: orders picked, packed and shipped per day."""


def shipped_per_day(db, since):
    rows = db.query(
        "SELECT substr(shipped_at, 1, 10) AS day, COUNT(*) AS n FROM shipments WHERE shipped_at >= ? "
        "GROUP BY day ORDER BY day",
        (since,),
    )
    return {row["day"]: row["n"] for row in rows}


def picks_per_wave(db, since):
    rows = db.query(
        "SELECT w.id, w.zone, COUNT(p.id) AS picks FROM pick_waves w "
        "LEFT JOIN pick_lists p ON p.created_at >= w.starts_at WHERE w.starts_at >= ? "
        "GROUP BY w.id ORDER BY w.starts_at",
        (since,),
    )
    return [dict(row) for row in rows]


def cancelled_share(db, since):
    """The share of orders placed since `since` that were cancelled, from 0 to 1."""
    row = db.query_one(
        "SELECT COUNT(*), SUM(status = 'cancelled') FROM orders WHERE placed_at >= ?", (since,)
    )
    total, cancelled = row[0], row[1] or 0
    return cancelled / total if total else 0.0
