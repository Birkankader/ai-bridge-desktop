"""Write repo/samples/access-sample.log and its report, tests/data/sample-report.json.

The report is made by the package in repo/ as it is (the starting code), so the visible test pins
today's figures.  Run: python make_fixture.py
"""

import json
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE / "repo"))

import loggen  # noqa: E402
from logstat.report import report_from_lines  # noqa: E402

lines = loggen.generate(20260314, 160, monitors=((90, "monitor-eu"),))
sample = HERE / "repo" / "samples" / "access-sample.log"
sample.parent.mkdir(exist_ok=True)
sample.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
report = report_from_lines(lines)
target = HERE / "repo" / "tests" / "data" / "sample-report.json"
target.parent.mkdir(exist_ok=True)
target.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")
print(len(lines), "lines;", report["sessions"], "sessions;", report["duplicates"], "duplicates")
