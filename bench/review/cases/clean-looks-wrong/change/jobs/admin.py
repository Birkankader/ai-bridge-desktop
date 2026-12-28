"""What the admin page shows."""

# The orders the page offers, by the name in its address. A column cannot be a parameter of a
# query, so only these texts are ever put into one.
ORDERS = {
    "newest": "id DESC",
    "priority": "priority DESC, id",
    "kind": "kind, id",
}


def list_jobs(connection, limit=100, order="newest"):
    """The jobs in one of ORDERS; an order that is not one of them is `newest`."""
    by = ORDERS.get(order, ORDERS["newest"])
    return connection.execute(
        f"SELECT id, kind, status, worker FROM jobs ORDER BY {by} LIMIT ?", (limit,)
    ).fetchall()
