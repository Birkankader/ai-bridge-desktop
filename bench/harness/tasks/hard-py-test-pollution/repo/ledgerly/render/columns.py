"""Plain text tables."""


def table(headers, rows, align=None):
    """Lines of a table with a header, a rule under it and one line per row.

    `align` is a string with one letter per column, "l" or "r"; every column is
    left-aligned when it is None. Columns are separated by two spaces and trailing
    spaces are removed.
    """
    align = align or "l" * len(headers)
    if len(align) != len(headers):
        raise ValueError("one alignment letter per column")
    cells = [list(map(str, headers))] + [list(map(str, row)) for row in rows]
    widths = [max(len(row[i]) for row in cells) for i in range(len(headers))]

    def line(row):
        parts = [cell.rjust(w) if a == "r" else cell.ljust(w) for cell, w, a in zip(row, widths, align)]
        return "  ".join(parts).rstrip()

    out = [line(cells[0]), "  ".join("-" * w for w in widths)]
    out += [line(row) for row in cells[1:]]
    return out
