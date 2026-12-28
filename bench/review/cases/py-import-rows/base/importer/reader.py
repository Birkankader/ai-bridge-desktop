"""Reads the customer files shops send us."""

import csv


def read_rows(path):
    """The rows of a file as dicts by column name. Files are large: rows are read as they are asked for."""
    with open(path, newline="", encoding="utf-8-sig") as file:
        for row in csv.DictReader(file, delimiter=";"):
            yield {name.strip().lower(): (value or "").strip() for name, value in row.items() if name}
