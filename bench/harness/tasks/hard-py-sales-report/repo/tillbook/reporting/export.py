"""Reports as CSV, for the finance team's spreadsheet.

Amounts in CSV are written in major units with the currency's decimals and no thousands
separator ('1234.56', '4560'), so a spreadsheet reads them as numbers.
"""

import csv
import io

from ..currency import get_currency

DAILY_COLUMNS = (
    "store",
    "day",
    "currency",
    "orders",
    "items",
    "gross",
    "discounts",
    "tax",
    "sales",
    "refund_count",
    "refunds",
    "net_sales",
    "collected",
    "over_short",
)

AMOUNT_COLUMNS = {"gross", "discounts", "tax", "sales", "refunds", "net_sales", "collected", "over_short"}


def plain_amount(amount, code):
    """An amount in major units without separators: 123456 USD is '1234.56', -5 USD '-0.05'."""
    currency = get_currency(code)
    sign = "-" if amount < 0 else ""
    whole, fraction = divmod(abs(amount), currency.factor)
    if not currency.minor_units:
        return f"{sign}{whole}"
    return f"{sign}{whole}.{fraction:0{currency.minor_units}d}"


def daily_rows(reports):
    """The CSV rows (dicts by column) of some daily reports."""
    rows = []
    for report in reports:
        values = report.to_dict()
        row = {}
        for column in DAILY_COLUMNS:
            value = values[column]
            row[column] = plain_amount(value, report.currency) if column in AMOUNT_COLUMNS else value
        rows.append(row)
    return rows


def write_daily_csv(reports, stream):
    """Write daily reports as CSV with a header row."""
    writer = csv.DictWriter(stream, fieldnames=DAILY_COLUMNS, lineterminator="\n")
    writer.writeheader()
    writer.writerows(daily_rows(reports))


def daily_csv(reports):
    """The CSV text of some daily reports."""
    buffer = io.StringIO()
    write_daily_csv(reports, buffer)
    return buffer.getvalue()
