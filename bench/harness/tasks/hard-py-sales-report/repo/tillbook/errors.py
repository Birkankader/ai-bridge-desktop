"""Exceptions tillbook raises on purpose.

Everything that comes from bad input (a malformed export, an unknown store code on the command
line) is a TillbookError, so the command line can print it as one line instead of a traceback.
"""


class TillbookError(Exception):
    """Base class of every error tillbook raises on purpose."""


class DataError(TillbookError):
    """An export file is malformed, or a record refers to something that does not exist.

    `source` and `line` say where, when known: the file name and the 1-based line number of a
    JSON Lines file."""

    def __init__(self, message, *, source=None, line=None):
        self.source = source
        self.line = line
        where = ""
        if source and line:
            where = f"{source}:{line}: "
        elif source:
            where = f"{source}: "
        super().__init__(where + message)


class UnknownStore(TillbookError):
    """A store code that is not in the export's stores.json."""

    def __init__(self, code):
        self.code = code
        super().__init__(f"unknown store {code!r}")


class UnknownProduct(TillbookError):
    """A SKU that is not in the export's catalog.json."""

    def __init__(self, sku):
        self.sku = sku
        super().__init__(f"unknown product {sku!r}")


class UnknownZone(TillbookError):
    """A time zone name that zones.py does not list."""

    def __init__(self, name):
        self.name = name
        super().__init__(f"unknown or unsupported time zone {name!r}")


class UnknownOrder(TillbookError):
    """An order id that is not in the export."""

    def __init__(self, order_id):
        self.order_id = order_id
        super().__init__(f"unknown order {order_id!r}")
