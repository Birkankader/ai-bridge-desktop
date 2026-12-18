"""Customers as CSV for the newsletter tool and the accountant."""

import csv
import io

from .names import display_name

HEADER = ("id", "name", "email", "city", "created_at")


def customers_csv(conn):
    """Every customer by id; `name` is the display name, a missing email or city an empty field."""
    buffer = io.StringIO()
    writer = csv.writer(buffer, lineterminator="\n")
    writer.writerow(HEADER)
    rows = conn.execute("SELECT id, given_name, family_name, email, city, created_at FROM customers ORDER BY id")
    for row in rows:
        writer.writerow((row["id"], display_name(row["given_name"], row["family_name"]), row["email"] or "", row["city"] or "", row["created_at"]))
    return buffer.getvalue()
