"""The text of the monthly mail."""

from reports import customers


def text(connection, first_day, last_day):
    waiting = customers.new_customers(connection)
    lines = [f"{len(waiting)} customers have not ordered yet.", "", "Orders and payments:"]
    for name, ordered, paid in customers.balances(connection, first_day, last_day):
        lines.append(f"  {name}: ordered {ordered / 100:.2f}, paid {paid / 100:.2f}")
    alone = customers.without_referrals(connection)
    lines += ["", f"{len(alone)} customers have not brought anyone yet."]
    return "\n".join(lines)
