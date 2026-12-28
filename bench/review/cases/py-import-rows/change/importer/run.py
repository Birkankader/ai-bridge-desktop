"""`import_file` puts a customer file into the database."""

from importer import store
from importer.reader import read_rows


class BadFile(Exception):
    """The file was not imported; `problems` says why, a line each."""

    def __init__(self, problems):
        super().__init__("\n".join(problems))
        self.problems = problems


def _problem(row, taken):
    """What is wrong with a row, or None. Remembers its address in `taken`."""
    email = row.get("email", "")
    if "@" not in email:
        return "the email address is missing or wrong"
    if email in taken:
        return f"{email} is there already"
    taken.add(email)
    credit = row.get("credit", "")
    if not credit.isdecimal():
        return f"the credit {credit!r} is not a whole number"
    return None


def import_file(connection, path):
    """Imports the whole file and returns how many rows it had, or raises BadFile and imports nothing."""
    rows = read_rows(path)
    taken = store.known_emails(connection)
    problems = []
    # Line 1 is the header.
    for line, row in enumerate(rows, start=2):
        problem = _problem(row, taken)
        if problem:
            problems.append(f"line {line}: {problem}")
    if problems:
        raise BadFile(problems)
    count = 0
    with connection:
        for row in rows:
            store.add_customer(connection, row["email"], row.get("name", ""), int(row["credit"]) * 100)
            count += 1
    return count
