"""Accounts and what moves between them. Amounts are whole cents."""


class NotEnough(Exception):
    pass


def balance(connection, account):
    row = connection.execute(
        "SELECT COALESCE(SUM(cents), 0) FROM entries WHERE account = ?", (account,)
    ).fetchone()
    return row[0]


def add_entry(connection, account, cents, reference):
    connection.execute(
        "INSERT INTO entries (account, cents, reference) VALUES (?, ?, ?)", (account, cents, reference)
    )
