"""`import_file` puts a customer file into the database."""

from importer import store
from importer.reader import read_rows


def import_file(connection, path):
    """Imports every row and returns how many there were. Stops at the first row that is wrong."""
    count = 0
    for row in read_rows(path):
        with connection:
            store.add_customer(connection, row["email"], row["name"], int(row["credit"]) * 100)
        count += 1
    return count
