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
