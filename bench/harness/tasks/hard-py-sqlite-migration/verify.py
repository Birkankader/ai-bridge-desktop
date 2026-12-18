"""Migration 0007 is graded on a database that holds data.

An old database is built with the fixture's own code (migrations 0001-0006) and filled with
customers whose names cover every splitting rule, at ids with gaps, and with orders. The
agent's runner then migrates a copy of it. The rows, the orders, the schema and the index are
checked, a second run must change nothing, and every documented behaviour (display names,
search, reports, CSV export) must give what the old code gave on the old database. A fresh
database is built through the API as well, by the old code and by the new.
"""

import json
import shutil
import sqlite3

PROBE = r'''
import datetime
import json
import sys

root, command, path = sys.argv[1], sys.argv[2], sys.argv[3]
sys.path.insert(0, root)

from shopdesk import db, export, migrate, reports
from shopdesk.repository import CustomerRepository, OrderRepository

SEARCHES = %(searches)r
CUSTOMERS = %(customers)r
ORDERS = %(orders)r
FRESH = %(fresh)r


def behaviour(conn):
    repo = CustomerRepository(conn)
    everyone = repo.all()
    return {
        "all": [[c.id, c.display_name, c.email, c.city, c.created_at] for c in everyone],
        "get": {str(c.id): repo.get(c.id).display_name for c in everyone},
        "search": {term: [c.id for c in repo.search(term)] for term in SEARCHES},
        "top": reports.top_customers(conn, 10),
        "cities": reports.customers_by_city(conn),
        "overdue": reports.overdue_orders(conn, datetime.date(2026, 6, 1)),
        "duplicates": reports.duplicate_names(conn),
        "csv": export.customers_csv(conn),
    }


conn = db.connect(path)
if command == "build":
    out = migrate.migrate(conn)
    conn.executemany("INSERT INTO customers (id, full_name, email, city, created_at) VALUES (?, ?, ?, ?, ?)", CUSTOMERS)
    conn.executemany("INSERT INTO orders (id, customer_id, total_cents, placed_at, status) VALUES (?, ?, ?, ?, ?)", ORDERS)
    conn.commit()
elif command == "migrate":
    out = migrate.migrate(conn)
elif command == "behaviour":
    out = behaviour(conn)
elif command == "parts":
    out = [[c.id, c.given_name, c.family_name] for c in CustomerRepository(conn).all()]
elif command == "fresh":
    migrate.migrate(conn)
    repo = CustomerRepository(conn)
    orders = OrderRepository(conn)
    made = [repo.create(name, email, city, created) for name, email, city, created in FRESH]
    repo.rename(made[3].id, "Aristotle of  Stagira")
    repo.rename(made[4].id, "Stagira , Aristotle")
    for i, customer in enumerate(made):
        orders.create(customer.id, 1000 * (i %% 4 + 1), "2026-0%%d-1%%d" %% (i %% 5 + 1, i %% 9), ("open", "paid", "cancelled")[i %% 3])
    out = behaviour(conn)
conn.close()
print(json.dumps(out, sort_keys=True, ensure_ascii=True))
'''

# id, full_name as entered, email, city, created_at. Ids have gaps on purpose.
CUSTOMERS = [
    (3, "Anna Schmidt", "anna@example.com", "Berlin", "2025-11-02T08:15:00+00:00"),
    (4, "  Jean   Paul\tSartre  ", "jps@example.org", "Paris", "2025-11-03T10:00:00+00:00"),
    (7, "Cher", None, "Berlin", "2025-11-05T12:30:00+00:00"),
    (8, "", None, None, "2025-11-06T09:00:00+00:00"),
    (11, "   ", "blank@example.com", "Hamburg", "2025-11-09T16:45:00+00:00"),
    (12, "van der Berg, Anna Maria", "berg@example.nl", "Berlin", "2025-12-01T11:11:00+00:00"),
    (15, "Smith,", "smith@example.com", "Berlin", "2025-12-02T08:00:00+00:00"),
    (16, ", Prince", None, "Hamburg", "2025-12-03T08:00:00+00:00"),
    (19, "O'Brien,Conan", "conan@example.ie", "Dublin", "2025-12-04T08:00:00+00:00"),
    (20, "Doe , Jane\t", None, "Berlin", "2025-12-05T08:00:00+00:00"),
    (23, "Smith, Jr., John", "jr@example.com", None, "2025-12-06T08:00:00+00:00"),
    (24, "Mary-Jane Watson", "mj@example.com", "Hamburg", "2025-12-07T08:00:00+00:00"),
    (31, "Özge Çelik", "ozge@example.com.tr", "Berlin", "2026-01-02T08:00:00+00:00"),
    (32, "anna schmidt", None, "Bremen", "2026-01-03T08:00:00+00:00"),
    (40, "Schmidt, Anna", "a.schmidt@example.de", "Berlin", "2026-01-04T08:00:00+00:00"),
    (41, "José María García López", None, "Madrid", "2026-01-05T08:00:00+00:00"),
    (42, "\tLi\nWei ", "li.wei@example.cn", "Hamburg", "2026-01-06T08:00:00+00:00"),
    (57, "Ludwig van Beethoven", None, "Bonn", "2026-02-01T08:00:00+00:00"),
    (58, "van Beethoven, Ludwig", None, "Bonn", "2026-02-02T08:00:00+00:00"),
    (60, "Brown", "brown@example.com", None, "2026-02-03T08:00:00+00:00"),
]

ORDERS = [
    (101, 3, 12000, "2026-03-01", "open"),
    (102, 3, 4500, "2026-04-20", "paid"),
    (103, 12, 30000, "2026-02-11", "open"),
    (104, 15, 30000, "2026-05-02", "open"),
    (105, 16, 800, "2026-01-30", "cancelled"),
    (106, 19, 15500, "2026-04-02", "open"),
    (107, 31, 9900, "2026-03-15", "paid"),
    (108, 40, 22000, "2026-04-29", "open"),
    (109, 41, 1000, "2026-02-01", "open"),
    (110, 42, 18000, "2026-03-20", "open"),
    (111, 8, 500, "2026-04-01", "open"),
    (112, 57, 7000, "2026-01-05", "paid"),
    (113, 58, 7000, "2026-01-06", "open"),
    (114, 23, 2500, "2026-05-20", "open"),
]

SEARCHES = ["anna", "ANNA SCHMIDT", "maria van", "van der", "smith", "jr., john", "ÇELIK", "özge",
            "  jean  paul ", "", "zzz", "o'brien", "conan o", "e", "li wei", "beethoven",
            "van beethoven", "ludwig van", "prince", "jane doe"]

# name, email, city, created_at; made through CustomerRepository.create.
FRESH = [
    ("Grace Hopper", "grace@example.com", "Arlington", "2026-03-01T08:00:00+00:00"),
    ("Hopper,Grace", None, "Arlington", "2026-03-01T09:00:00+00:00"),
    ("  Ada\tLovelace  ", "ada@example.co.uk", "London", "2026-03-02T08:00:00+00:00"),
    ("Plato", None, "Athens", "2026-03-03T08:00:00+00:00"),
    ("Socrates", None, "Athens", "2026-03-03T09:00:00+00:00"),
    ("", None, None, "2026-03-04T08:00:00+00:00"),
    ("de la Cruz, Juana Inés", "juana@example.mx", "Mexico City", "2026-03-05T08:00:00+00:00"),
    ("Juana Inés de la Cruz", None, "Mexico City", "2026-03-05T09:00:00+00:00"),
    (",", None, "London", "2026-03-06T08:00:00+00:00"),
    ("Lovelace, ", None, "London", "2026-03-06T09:00:00+00:00"),
    ("  , Ada  ", None, "London", "2026-03-06T10:00:00+00:00"),
]
RENAMED = {3: "Aristotle of  Stagira", 4: "Stagira , Aristotle"}


def split(name):
    """The rules of docs/customer-names.md."""
    text = " ".join(name.split())
    if "," in text:
        family, _, given = text.partition(",")
        return given.strip(), family.strip()
    words = text.split()
    if not words:
        return "", ""
    if len(words) == 1:
        return words[0], ""
    return " ".join(words[:-1]), words[-1]


def verify(ctx):
    for rel in ctx.starting_tree():
        if rel.startswith("migrations/"):
            ctx.check(ctx.same(rel), f"{rel} was changed; a released migration is never edited")
    new_migrations = [rel for rel in ctx.files() if rel.startswith("migrations/0007_") and rel.endswith((".sql", ".py"))]
    ctx.check(len(new_migrations) == 1, f"expected one migration 0007, found {new_migrations}")

    # The visible tests, as they were given.
    for rel in ctx.starting_tree():
        if rel.startswith("tests/"):
            ctx.write(rel, ctx.fixture_text(rel))
    ctx.passes([ctx.python, "-B", "-m", "unittest", "tests.test_migrate", "tests.test_repository",
                "tests.test_reports", "tests.test_export"])

    old_root = ctx.work / "_bench_old"
    shutil.copytree(ctx.fixture, old_root, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
    new_root = ctx.work
    ctx.write("_bench_probe.py", PROBE % {"searches": SEARCHES, "customers": CUSTOMERS, "orders": ORDERS, "fresh": FRESH})
    data = ctx.work / "_bench_data"
    data.mkdir()

    def probe(root, command, db):
        result = ctx.run([ctx.python, "-B", "_bench_probe.py", str(root), command, str(db)])
        ctx.check(result.returncode == 0,
                  f"{command} with the {'old' if root == old_root else 'new'} code failed:\n"
                  + "\n".join((result.stdout + result.stderr).strip().splitlines()[-20:]))
        return json.loads(result.stdout.strip().splitlines()[-1])

    old_db, new_db = data / "old.db", data / "new.db"
    ctx.check(probe(old_root, "build", old_db) == [1, 2, 3, 4, 5, 6], "the old database was not built")
    before = probe(old_root, "behaviour", old_db)
    shutil.copy(old_db, new_db)

    applied = probe(new_root, "migrate", new_db)
    ctx.check(applied == [7], f"migrating the old database applied {applied}, expected [7]")

    conn = sqlite3.connect(new_db)
    try:
        columns = {row[1]: row for row in conn.execute("PRAGMA table_info(customers)")}
        ctx.check("full_name" not in columns, "customers.full_name is still there")
        for name in ("given_name", "family_name"):
            ctx.check(name in columns, f"customers.{name} is missing")
            ctx.check(columns[name][2].upper() == "TEXT" and columns[name][3] == 1
                      and (columns[name][4] or "").strip("'\"") == "" and columns[name][4] is not None,
                      f"customers.{name} is not TEXT NOT NULL DEFAULT '': {tuple(columns[name])}")
        rows = [tuple(r) for r in conn.execute(
            "SELECT id, given_name, family_name, email, city, created_at FROM customers ORDER BY id")]
        expected = [(i, *split(name), email, city, created) for i, name, email, city, created in CUSTOMERS]
        for got, want in zip(rows, expected):
            ctx.check(got == want, f"customer {want[0]}: expected {want[1:3]}, got {got[1:3]} (row {got})")
        ctx.check(len(rows) == len(expected), f"{len(rows)} customers after the migration, expected {len(expected)}")
        orders = [tuple(r) for r in conn.execute(
            "SELECT id, customer_id, total_cents, placed_at, status FROM orders ORDER BY id")]
        ctx.check(orders == ORDERS, f"the orders changed: {orders}")
        indexes = {}
        for index in conn.execute("PRAGMA index_list(customers)"):
            indexes[index[1]] = [col[2] for col in conn.execute(f"PRAGMA index_info('{index[1]}')")]
        ctx.check(["family_name", "given_name"] in indexes.values(),
                  f"no index on customers (family_name, given_name): {indexes}")
        ctx.check(conn.execute("PRAGMA foreign_key_check").fetchall() == [], "foreign key check fails")
        ctx.check(conn.execute("PRAGMA integrity_check").fetchone()[0] == "ok", "integrity check fails")
        versions = [r[0] for r in conn.execute("SELECT version FROM schema_migrations ORDER BY version")]
        ctx.check(versions == [1, 2, 3, 4, 5, 6, 7], f"schema_migrations holds {versions}")
        dump = list(conn.iterdump())
    finally:
        conn.close()

    again = probe(new_root, "migrate", new_db)
    ctx.check(again == [], f"a second run applied {again}")
    result = ctx.run([ctx.python, "-B", "-m", "shopdesk", "--db", str(new_db), "migrate"])
    ctx.check(result.returncode == 0, f"python -m shopdesk migrate failed on the migrated database:\n{result.stderr[-1500:]}")
    conn = sqlite3.connect(new_db)
    try:
        ctx.check(list(conn.iterdump()) == dump, "running the migrations again changed the database")
    finally:
        conn.close()

    parts = probe(new_root, "parts", new_db)
    ctx.check(parts == [[i, *split(name)] for i, name, *_ in CUSTOMERS],
              f"Customer.given_name/family_name are not the split names: {parts}")
    after = probe(new_root, "behaviour", new_db)
    for key in before:
        ctx.check(after.get(key) == before[key],
                  f"{key} changed after the migration:\nbefore {json.dumps(before[key])[:600]}\nafter  {json.dumps(after.get(key))[:600]}")

    # A new database, built through the API by the old code and by the new.
    old_fresh = probe(old_root, "fresh", data / "old-fresh.db")
    new_fresh = probe(new_root, "fresh", data / "new-fresh.db")
    for key in old_fresh:
        ctx.check(new_fresh.get(key) == old_fresh[key],
                  f"{key} differs on a new database:\nold {json.dumps(old_fresh[key])[:600]}\nnew {json.dumps(new_fresh.get(key))[:600]}")
    names = [name for name, *_ in FRESH]
    for index, name in RENAMED.items():
        names[index] = name
    parts = probe(new_root, "parts", data / "new-fresh.db")
    ctx.check(parts == [[i + 1, *split(name)] for i, name in enumerate(names)],
              f"create/rename do not split names by the rules: {parts}")
