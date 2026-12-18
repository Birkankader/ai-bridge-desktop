"""The command line: python -m shopdesk --db shop.db <command>."""

import argparse
import datetime
import sys

from . import db, export, migrate, reports


def main(argv=None):
    parser = argparse.ArgumentParser(prog="shopdesk")
    parser.add_argument("--db", required=True, help="the SQLite file")
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("migrate", help="create or update the schema")
    report = commands.add_parser("report", help="print a report")
    report.add_argument("name", choices=["top", "cities", "overdue", "duplicates"])
    commands.add_parser("export", help="customers as CSV")
    args = parser.parse_args(argv)

    conn = db.connect(args.db)
    try:
        if args.command == "migrate":
            applied = migrate.migrate(conn)
            print("applied: " + (", ".join(f"{v:04d}" for v in applied) if applied else "nothing"))
        elif args.command == "export":
            sys.stdout.write(export.customers_csv(conn))
        elif args.name == "top":
            for row in reports.top_customers(conn):
                print(f"{row['total_cents'] / 100:>10.2f}  {row['orders']:>3}  {row['name']}")
        elif args.name == "cities":
            for city, people in reports.customers_by_city(conn).items():
                print(f"{city}: {', '.join(people)}")
        elif args.name == "overdue":
            for row in reports.overdue_orders(conn, datetime.date.today()):
                print(f"#{row['order']}  {row['placed_at']}  {row['total_cents'] / 100:.2f}  {row['customer']}")
        else:
            for name, ids in reports.duplicate_names(conn):
                print(f"{name}: {', '.join(map(str, ids))}")
    finally:
        conn.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
