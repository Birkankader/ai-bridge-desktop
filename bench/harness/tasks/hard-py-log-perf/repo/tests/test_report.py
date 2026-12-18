import io
import json
import pathlib
import unittest

from logstat.cli import main
from logstat.report import nightly_report, report_from_lines, to_text

from .helpers import event

ROOT = pathlib.Path(__file__).resolve().parent.parent
SAMPLE = ROOT / "samples" / "access-sample.log"
SAMPLE_REPORT = ROOT / "tests" / "data" / "sample-report.json"


class ReportTest(unittest.TestCase):
    def test_keys(self):
        report = nightly_report([event(0, "a", "/"), event(9, "a", "/cart")])
        self.assertEqual(list(report), [
            "malformed", "events", "duplicates", "users", "sessions", "page_views", "errors", "bounce_rate",
            "median_session_seconds", "p90_session_seconds", "peak_concurrent_sessions", "peak_at",
            "top_pages", "top_entry_pages", "top_exit_pages", "top_users", "slowest_pages",
        ])
        self.assertEqual(report["peak_at"], "2026-03-14T08:00:00Z")

    def test_empty_log(self):
        report = report_from_lines(["# nothing today", "oops"])
        self.assertEqual(report["malformed"], 1)
        self.assertEqual(report["sessions"], 0)
        self.assertEqual(report["bounce_rate"], 0.0)
        self.assertIsNone(report["median_session_seconds"])
        self.assertEqual((report["peak_concurrent_sessions"], report["peak_at"]), (0, None))
        self.assertIn("(none)", to_text(report))

    def test_sample_day(self):
        with open(SAMPLE, encoding="utf-8") as stream:
            report = report_from_lines(stream)
        expected = json.loads(SAMPLE_REPORT.read_text(encoding="utf-8"))
        self.assertEqual(report, expected)

    def test_cli(self):
        out = io.StringIO()
        self.assertEqual(main(["report", str(SAMPLE), "--top", "3"], out=out), 0)
        self.assertTrue(out.getvalue().startswith("Traffic report\n"))
        out = io.StringIO()
        main(["report", str(SAMPLE), "--json"], out=out)
        self.assertEqual(json.loads(out.getvalue())["sessions"], json.loads(SAMPLE_REPORT.read_text())["sessions"])
        out = io.StringIO()
        main(["sessions", str(SAMPLE), "--user", "monitor-eu"], out=out)
        self.assertTrue(out.getvalue().startswith("monitor-eu#1 "))


if __name__ == "__main__":
    unittest.main()
