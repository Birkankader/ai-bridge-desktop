"""Figures about customers for the monthly mail."""


def new_customers(connection):
    """Everyone who has no order yet: (id, name), by name."""
    return connection.execute(
        """
        SELECT c.id, c.name
        FROM customers c
        WHERE NOT EXISTS (SELECT 1 FROM orders o WHERE o.customer_id = c.id)
        ORDER BY c.name
        """
    ).fetchall()


def balances(connection, first_day, last_day):
    """What each customer ordered and paid for orders of a period, both days included.

    The days are texts like 2026-03-31. Rows are (name, ordered cents, paid cents), the largest
    orders first."""
    return connection.execute(
        """
        SELECT c.name, SUM(l.cents) AS ordered, COALESCE(SUM(p.cents), 0) AS paid
        FROM customers c
        JOIN orders o ON o.customer_id = c.id
        JOIN order_lines l ON l.order_id = o.id
        LEFT JOIN payments p ON p.order_id = o.id
        WHERE o.placed_at BETWEEN ? AND ?
        GROUP BY c.id, c.name
        ORDER BY ordered DESC
        """,
        (first_day, last_day),
    ).fetchall()


def without_referrals(connection):
    """Customers who have not brought anyone yet: (id, name), by name."""
    return connection.execute(
        """
        SELECT id, name
        FROM customers
        WHERE id NOT IN (SELECT referred_by FROM customers)
        ORDER BY name
        """
    ).fetchall()
