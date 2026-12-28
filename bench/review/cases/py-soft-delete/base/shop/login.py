"""Signing in with an email address and a password."""

from shop import passwords


def sign_in(connection, email, password):
    """The customer's id, or None when the address or the password is wrong."""
    row = connection.execute(
        "SELECT id, password_hash FROM customers WHERE email = ?", (email.lower(),)
    ).fetchone()
    if row is None or not passwords.matches(password, row[1]):
        return None
    return row[0]
