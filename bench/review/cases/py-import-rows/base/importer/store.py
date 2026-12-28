"""The customers table: (id INTEGER PRIMARY KEY, email TEXT NOT NULL UNIQUE, name TEXT, credit_cents INTEGER)."""


def add_customer(connection, email, name, credit_cents):
    connection.execute(
        "INSERT INTO customers (email, name, credit_cents) VALUES (?, ?, ?)",
        (email.casefold(), name, credit_cents),
    )


def known_emails(connection):
    return {row[0] for row in connection.execute("SELECT email FROM customers")}
