import pathlib
import tempfile
import unittest

from shopdesk import db, migrate


class RunnerTest(unittest.TestCase):
    def setUp(self):
        self.dir = pathlib.Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.conn = db.connect(":memory:")
        self.addCleanup(self.conn.close)

    def write(self, name, text):
        (self.dir / name).write_text(text, encoding="utf-8")

    def tables(self):
        return {row[0] for row in self.conn.execute("SELECT name FROM sqlite_master WHERE type = 'table'")}

    def test_sql_and_python_migrations_in_order(self):
        self.write("0002_add_rows.py", "def upgrade(conn):\n    conn.execute(\"INSERT INTO things (label) VALUES ('a')\")\n")
        self.write("0001_create_things.sql", "CREATE TABLE things (id INTEGER PRIMARY KEY, label TEXT);")
        self.assertEqual(migrate.migrate(self.conn, self.dir), [1, 2])
        self.assertEqual(self.conn.execute("SELECT label FROM things").fetchall()[0][0], "a")
        names = [tuple(row) for row in self.conn.execute("SELECT version, name FROM schema_migrations ORDER BY version")]
        self.assertEqual(names, [(1, "create_things"), (2, "add_rows")])

    def test_second_run_applies_nothing(self):
        self.write("0001_create_things.sql", "CREATE TABLE things (id INTEGER PRIMARY KEY);")
        migrate.migrate(self.conn, self.dir)
        self.assertEqual(migrate.migrate(self.conn, self.dir), [])

    def test_failed_migration_is_rolled_back(self):
        self.write("0001_create_things.sql", "CREATE TABLE things (id INTEGER PRIMARY KEY);")
        self.write("0002_broken.sql", "CREATE TABLE more (id INTEGER);\nINSERT INTO missing VALUES (1);")
        with self.assertRaises(migrate.MigrationError):
            migrate.migrate(self.conn, self.dir)
        self.assertEqual(migrate.applied_versions(self.conn), {1})
        self.assertNotIn("more", self.tables())

    def test_failed_python_migration_is_rolled_back(self):
        self.write("0001_create_things.sql", "CREATE TABLE things (id INTEGER PRIMARY KEY, label TEXT);")
        self.write("0002_half.py", "def upgrade(conn):\n    conn.execute(\"INSERT INTO things (label) VALUES ('x')\")\n    raise RuntimeError('stop')\n")
        with self.assertRaises(migrate.MigrationError):
            migrate.migrate(self.conn, self.dir)
        self.assertEqual(self.conn.execute("SELECT COUNT(*) FROM things").fetchone()[0], 0)
        self.assertEqual(migrate.applied_versions(self.conn), {1})

    def test_target(self):
        self.write("0001_a.sql", "CREATE TABLE a (id INTEGER);")
        self.write("0002_b.sql", "CREATE TABLE b (id INTEGER);")
        self.assertEqual(migrate.migrate(self.conn, self.dir, target=1), [1])
        self.assertEqual(migrate.migrate(self.conn, self.dir), [2])

    def test_bad_names_and_duplicates(self):
        self.write("0001_a.sql", "")
        self.write("0001_b.sql", "")
        with self.assertRaises(migrate.MigrationError):
            migrate.discover(self.dir)
        (self.dir / "0001_b.sql").unlink()
        self.write("2_Second.sql", "")
        with self.assertRaises(migrate.MigrationError):
            migrate.discover(self.dir)

    def test_python_migration_needs_upgrade(self):
        self.write("0001_nothing.py", "VALUE = 1\n")
        with self.assertRaises(migrate.MigrationError):
            migrate.migrate(self.conn, self.dir)


class AppMigrationsTest(unittest.TestCase):
    def test_every_migration_applies_to_an_empty_database(self):
        conn = db.connect(":memory:")
        self.addCleanup(conn.close)
        applied = migrate.migrate(conn)
        self.assertEqual(applied, [m.version for m in migrate.discover()])
        self.assertEqual(migrate.migrate(conn), [])
        self.assertEqual(conn.execute("PRAGMA foreign_key_check").fetchall(), [])


if __name__ == "__main__":
    unittest.main()
