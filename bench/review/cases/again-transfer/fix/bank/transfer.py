"""Moving money between two accounts of the bank."""

from bank import ledger


class InvalidAmount(ValueError):
    pass


def transfer(connection, source, target, cents, reference):
    """Moves `cents` from one account to the other: both entries or neither."""
    if cents < 0:
        raise InvalidAmount(cents)
    if ledger.balance(connection, source) <= cents:
        raise ledger.NotEnough(source)
    with connection:
        ledger.add_entry(connection, source, -cents, reference)
        ledger.add_entry(connection, target, cents, reference)
