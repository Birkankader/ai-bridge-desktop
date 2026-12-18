"""The command line: python -m tillbook COMMAND EXPORT [options].

Commands:

  daily EXPORT --store CODE --date YYYY-MM-DD [--hours] [--categories]
      the daily sales report of one store's business day
  period EXPORT --store CODE --from YYYY-MM-DD --to YYYY-MM-DD [--csv FILE]
      one row per business day and a total; --csv also writes the days as CSV
  summary EXPORT --date YYYY-MM-DD
      a row per store for one business day, each in its own currency
  cashup EXPORT --store CODE --date YYYY-MM-DD [--float AMOUNT] [METHOD=AMOUNT ...]
      what each payment method should hold at closing, against what was counted
  compare EXPORT --store CODE --date YYYY-MM-DD
      a business day against the same weekday a week before
  order EXPORT ORDER_ID
      one order priced line by line, as on its receipt
  audit EXPORT [--store CODE]
      voided orders, large and late refunds
  stores EXPORT
      the stores of the export
  check EXPORT
      what is wrong with an export; exits 1 when something is

EXPORT is the folder of a till export (docs/export-format.md). Errors in the export or the
arguments are printed as one line, and the exit code is 2.
"""

import argparse
import sys

from . import __version__, audit, cashup, clock, storage, validation
from .currency import parse_amount
from .errors import TillbookError
from .ledger import Ledger
from .reporting import compare, export, summary, tables
from .reporting.daily import daily_report
from .reporting.period import period_report


def _day(text):
    try:
        return clock.parse_day(text)
    except TillbookError as error:
        raise argparse.ArgumentTypeError(str(error)) from None


def build_parser():
    parser = argparse.ArgumentParser(prog="tillbook", description="Sales ledger and reports of the store chain.")
    parser.add_argument("--version", action="version", version=f"tillbook {__version__}")
    commands = parser.add_subparsers(dest="command", required=True, metavar="COMMAND")

    daily = commands.add_parser("daily", help="the sales report of one store's business day")
    daily.add_argument("export", help="folder of a till export")
    daily.add_argument("--store", required=True, help="store code, e.g. TYO-01")
    daily.add_argument("--date", required=True, type=_day, help="the business day, YYYY-MM-DD")
    daily.add_argument("--hours", action="store_true", help="add sales by hour of the store's clock")
    daily.add_argument("--categories", action="store_true", help="add sales by product category")

    period = commands.add_parser("period", help="one row per business day of a period")
    period.add_argument("export", help="folder of a till export")
    period.add_argument("--store", required=True, help="store code")
    period.add_argument("--from", dest="first", required=True, type=_day, help="first business day")
    period.add_argument("--to", dest="last", required=True, type=_day, help="last business day (included)")
    period.add_argument("--csv", metavar="FILE", help="also write the days as CSV to FILE")

    chain = commands.add_parser("summary", help="a row per store for one business day")
    chain.add_argument("export", help="folder of a till export")
    chain.add_argument("--date", required=True, type=_day, help="the business day, YYYY-MM-DD")

    closing = commands.add_parser("cashup", help="expected against counted amounts at closing")
    closing.add_argument("export", help="folder of a till export")
    closing.add_argument("--store", required=True, help="store code")
    closing.add_argument("--date", required=True, type=_day, help="the business day, YYYY-MM-DD")
    closing.add_argument("--float", dest="float_amount", default="0", help="the opening cash float, e.g. 150.00")
    closing.add_argument("counted", nargs="*", metavar="METHOD=AMOUNT", help="counted amounts, e.g. cash=1,204.50")

    week = commands.add_parser("compare", help="a business day against the same weekday a week before")
    week.add_argument("export", help="folder of a till export")
    week.add_argument("--store", required=True, help="store code")
    week.add_argument("--date", required=True, type=_day, help="the business day, YYYY-MM-DD")

    order = commands.add_parser("order", help="one order priced line by line")
    order.add_argument("export", help="folder of a till export")
    order.add_argument("order_id", help="the order's id")

    review = commands.add_parser("audit", help="voided orders, large and late refunds")
    review.add_argument("export", help="folder of a till export")
    review.add_argument("--store", help="only this store")

    stores = commands.add_parser("stores", help="list the stores of an export")
    stores.add_argument("export", help="folder of a till export")

    check = commands.add_parser("check", help="list what is wrong with an export")
    check.add_argument("export", help="folder of a till export")
    return parser


def main(argv=None, out=None):
    """Run the command line; returns the exit code."""
    out = out or sys.stdout
    args = build_parser().parse_args(argv)
    try:
        return COMMANDS[args.command](args, out)
    except TillbookError as error:
        print(f"tillbook: {error}", file=sys.stderr)
        return 2


def run_daily(args, out):
    ledger = Ledger.load(args.export)
    report = daily_report(ledger, args.store, args.date)
    out.write(tables.render_daily(report, hours=args.hours, by_category=args.categories))
    return 0


def run_period(args, out):
    ledger = Ledger.load(args.export)
    report = period_report(ledger, args.store, args.first, args.last)
    out.write(tables.render_period(report))
    if args.csv:
        with open(args.csv, "w", encoding="utf-8", newline="") as stream:
            export.write_daily_csv(report.days, stream)
    return 0


def run_summary(args, out):
    ledger = Ledger.load(args.export)
    out.write(summary.render_summary(args.date, summary.chain_summary(ledger, args.date)))
    return 0


def run_cashup(args, out):
    ledger = Ledger.load(args.export)
    currency = ledger.store(args.store).currency
    counted = cashup.parse_counts(args.counted, currency)
    result = cashup.cash_up(ledger, args.store, args.date, counted, parse_amount(args.float_amount, currency))
    out.write(cashup.render_cash_up(result))
    return 0


def run_compare(args, out):
    ledger = Ledger.load(args.export)
    out.write(compare.render_changes(compare.week_on_week(ledger, args.store, args.date)))
    return 0


def run_order(args, out):
    ledger = Ledger.load(args.export)
    out.write(tables.render_order(ledger.priced_order(args.order_id)))
    return 0


def run_audit(args, out):
    ledger = Ledger.load(args.export)
    if args.store:
        ledger.store(args.store)
    entries = audit.audit(ledger, args.store)
    for entry in entries:
        out.write(f"{entry}\n")
    out.write(f"{len(entries)} to look at\n")
    return 0


def run_stores(args, out):
    dataset = storage.load_dataset(args.export)
    out.write(tables.render_stores(dataset.stores))
    return 0


def run_check(args, out):
    problems = validation.check_dataset(storage.load_dataset(args.export))
    for problem in problems:
        out.write(f"{problem}\n")
    out.write(f"{len(problems)} problem{'s' if len(problems) != 1 else ''}\n")
    return 1 if problems else 0


COMMANDS = {
    "daily": run_daily,
    "period": run_period,
    "summary": run_summary,
    "cashup": run_cashup,
    "compare": run_compare,
    "order": run_order,
    "audit": run_audit,
    "stores": run_stores,
    "check": run_check,
}
