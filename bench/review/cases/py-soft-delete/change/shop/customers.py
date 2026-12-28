"""The customers table. A connection commits when its `with` block ends."""

import sqlite3

from shop import passwords


class EmailTaken(Exception):
    pass


def register(connection, email, name, password):
    """A new customer's id. EmailTaken when a customer already has this address."""
    try:
        with connection:
            cursor = connection.execute(
                "INSERT INTO customers (email, name, password_hash) VALUES (?, ?, ?)",
                (email.lower(), name, passwords.make_hash(password)),
            )
    except sqlite3.IntegrityError as error:
        raise EmailTaken(email) from error
    return cursor.lastrowid


def list_customers(connection):
    return connection.execute(
        "SELECT id, email, name FROM customers WHERE deleted_at IS NULL ORDER BY name"
    ).fetchall()


def delete(connection, customer_id):
    """Closes the account and keeps its row for the books. The same person may register again later."""
    with connection:
        connection.execute(
            "UPDATE customers SET deleted_at = datetime('now') WHERE id = ? AND deleted_at IS NULL",
            (customer_id,),
        )
