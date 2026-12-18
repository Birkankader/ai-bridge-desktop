import contextlib
import io
import pathlib
import tempfile
import unittest

from tillbook.cli import main

from tests.helpers import EXPORT


def run(*argv):
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stderr(err):
        code = main([str(arg) for arg in argv], out=out)
    return code, out.getvalue(), err.getvalue()


class CommandLineTest(unittest.TestCase):
    def test_stores(self):
        code, out, _ = run("stores", EXPORT)
        self.assertEqual(code, 0)
        self.assertIn("TYO-01  Asia/Tokyo (UTC+09:00)", out)
        self.assertIn("PHX-01  America/Phoenix (UTC-07:00)", out)

    def test_daily(self):
        code, out, _ = run("daily", EXPORT, "--store", "RKV-01", "--date", "2026-03-02")
        self.assertEqual(code, 0)
        self.assertIn("Store     RKV-01  Reykjavik Laugavegur", out)
        self.assertIn("Orders                        18", out)

    def test_period_with_csv(self):
        with tempfile.TemporaryDirectory() as folder:
            target = pathlib.Path(folder) / "days.csv"
            code, out, _ = run("period", EXPORT, "--store", "RKV-01", "--from", "2026-03-01", "--to", "2026-03-03",
                               "--csv", target)
            rows = target.read_text(encoding="utf-8").splitlines()
        self.assertEqual(code, 0)
        self.assertIn("Total", out)
        self.assertEqual(len(rows), 4)

    def test_order(self):
        code, out, _ = run("order", EXPORT, "RKV-01-20260302-0001")
        self.assertEqual(code, 0)
        self.assertIn("business day 2026-03-02", out)
        self.assertIn("Total", out)

    def test_check(self):
        code, out, _ = run("check", EXPORT)
        self.assertEqual((code, out), (0, "0 problems\n"))

    def test_unknown_store(self):
        code, _, err = run("daily", EXPORT, "--store", "XXX-01", "--date", "2026-03-02")
        self.assertEqual(code, 2)
        self.assertIn("unknown store 'XXX-01'", err)


if __name__ == "__main__":
    unittest.main()
