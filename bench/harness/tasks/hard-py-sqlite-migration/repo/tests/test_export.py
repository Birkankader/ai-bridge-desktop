import contextlib
import io
import os
import tempfile
import unittest

from shopdesk import __main__ as cli
from shopdesk.export import customers_csv
from shopdesk.repository import CustomerRepository
from tests.support import fresh_db


class ExportTest(unittest.TestCase):
    def test_csv(self):
        conn = fresh_db(self)
        customers = CustomerRepository(conn)
        customers.create("Schmidt, Anna", "anna@example.com", "Berlin", "2026-01-05T09:00:00+00:00")
        customers.create("Cher", None, None, "2026-01-06T10:30:00+00:00")
        self.assertEqual(customers_csv(conn), (
            "id,name,email,city,created_at\n"
            "1,Anna Schmidt,anna@example.com,Berlin,2026-01-05T09:00:00+00:00\n"
            "2,Cher,,,2026-01-06T10:30:00+00:00\n"
        ))


class CommandLineTest(unittest.TestCase):
    def run_cli(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            self.assertEqual(cli.main(["--db", self.path, *args]), 0)
        return out.getvalue()

    def test_migrate_then_export(self):
        folder = self.enterContext(tempfile.TemporaryDirectory())
        self.path = os.path.join(folder, "shop.db")
        self.assertTrue(self.run_cli("migrate").startswith("applied: 0001, 0002"))
        self.assertEqual(self.run_cli("migrate"), "applied: nothing\n")
        self.assertEqual(self.run_cli("export"), "id,name,email,city,created_at\n")
        self.assertEqual(self.run_cli("report", "duplicates"), "")


if __name__ == "__main__":
    unittest.main()
