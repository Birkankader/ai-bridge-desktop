"""Email addresses are compared without case: store them trimmed and in lower case.

Empty addresses become NULL, so the UNIQUE constraint does not treat them as one address.
"""


def upgrade(conn):
    rows = conn.execute("SELECT id, email FROM customers WHERE email IS NOT NULL").fetchall()
    for row in rows:
        email = row["email"].strip().lower() or None
        if email != row["email"]:
            conn.execute("UPDATE customers SET email = ? WHERE id = ?", (email, row["id"]))
