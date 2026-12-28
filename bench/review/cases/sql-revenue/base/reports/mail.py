"""The text of the monthly mail."""

from reports import customers


def text(connection):
    waiting = customers.new_customers(connection)
    return f"{len(waiting)} customers have not ordered yet."
