"""Invoice numbers: a prefix, the year and a sequence that starts again every year."""

import re

NUMBER_FORMAT = "{prefix}-{year}-{sequence:04d}"
NUMBER_PATTERN = re.compile(r"^(?P<prefix>[A-Z]+)-(?P<year>\d{4})-(?P<sequence>\d{4,})$")


class InvoiceNumberer:
    """Hands out invoice numbers such as INV-2026-0001.

    Each numberer keeps its own counters, one per year; `seen` tells it about numbers
    that were issued before it existed, so it never hands one out twice.
    """

    def __init__(self, prefix="INV"):
        if not prefix.isalpha() or not prefix.isupper():
            raise ValueError("the prefix is upper case letters")
        self.prefix = prefix
        self._last = {}

    def next(self, issued):
        year = issued.year
        sequence = self._last.get(year, 0) + 1
        self._last[year] = sequence
        return NUMBER_FORMAT.format(prefix=self.prefix, year=year, sequence=sequence)

    def seen(self, number):
        parts = parse(number)
        if parts["prefix"] != self.prefix:
            return
        year = parts["year"]
        self._last[year] = max(self._last.get(year, 0), parts["sequence"])


def parse(number):
    """The parts of an invoice number: {"prefix": "INV", "year": 2026, "sequence": 1}."""
    match = NUMBER_PATTERN.match(number)
    if not match:
        raise ValueError(f"not an invoice number: {number!r}")
    return {
        "prefix": match["prefix"],
        "year": int(match["year"]),
        "sequence": int(match["sequence"]),
    }
