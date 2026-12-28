"""What an account's holder is shown."""


def lines(connection, account):
    """The entries of an account, the newest first: (cents, reference)."""
    return connection.execute(
        "SELECT cents, reference FROM entries WHERE account = ? ORDER BY id DESC", (account,)
    ).fetchall()
