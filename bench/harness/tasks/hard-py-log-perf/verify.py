import json
import pathlib
import shutil
import subprocess
import tempfile

TESTS = [
    "tests/__init__.py", "tests/helpers.py", "tests/test_events.py", "tests/test_sessions.py",
    "tests/test_figures.py", "tests/test_report.py",
]
DATA = ["samples/access-sample.log", "tests/data/sample-report.json"]
REFERENCE_FILES = ["sessions.py", "pages.py", "users.py", "concurrency.py"]

BIG_SEED, BIG_USERS = 314159, 27000

def at(seconds):
    return f"2026-03-14T{8 + seconds // 3600:02d}:{seconds // 60 % 60:02d}:{seconds % 60:02d}Z"


# Hand-made logs for the rules' edge cases: (name, lines, gap, top).
EDGE_CASES = [
    ("gap boundary", [f"{at(s)} user=a path=/p{s} status=200" for s in (0, 1800, 3601, 5401, 7202, 7202)], 1800, 10),
    ("same second keeps log order", [
        f"{at(5)} user=a path=/b status=200", f"{at(3)} user=a path=/a status=200", f"{at(5)} user=a path=/c status=200",
        f"{at(5)} user=a path=/b status=500 ms=9", f"{at(5)} user=a path=/c status=404", f"{at(3)} user=a path=/z status=200",
        f"{at(3)} user=b path=/z status=200", f"{at(3)} user=b path=/a status=200",
    ], 1800, 10),
    ("duplicate failed first", [
        f"{at(0)} user=a path=/pay status=502 ms=900", f"{at(0)} user=a path=/pay status=200 ms=40",
        f"{at(1)} user=a path=/pay status=200 ms=41", f"{at(1)} user=a path=/done status=200",
        f"{at(0)} user=b path=/pay status=200 ms=30", f"{at(0)} user=b path=/pay status=503 ms=31",
    ], 1800, 10),
    ("duplicate between other paths", [
        f"{at(7)} user=a path=/x status=200", f"{at(7)} user=a path=/y status=200",
        f"{at(7)} user=a path=/x status=404", f"{at(7)} user=a path=/y status=200", f"{at(8)} user=a path=/x status=200",
    ], 1800, 10),
    ("sessions without page views", [
        f"{at(0)} user=a path=/gone status=404", f"{at(9)} user=a path=/err status=500",
        f"{at(0)} user=b path=/ status=200", f"{at(4)} user=c path=/gone status=410", f"{at(4)} user=c path=/ status=301",
    ], 1800, 10),
    ("busiest second includes both ends", [
        f"{at(0)} user=a path=/ status=200", f"{at(100)} user=a path=/ status=200",
        f"{at(100)} user=b path=/ status=200", f"{at(250)} user=b path=/ status=200",
        f"{at(250)} user=c path=/ status=200", f"{at(250)} user=d path=/ status=500",
        f"{at(251)} user=e path=/ status=200",
    ], 1800, 10),
    ("earliest of equal peaks", [
        f"{at(10)} user=a path=/ status=200", f"{at(20)} user=a path=/ status=200",
        f"{at(15)} user=b path=/ status=200", f"{at(500)} user=c path=/ status=200",
        f"{at(500)} user=d path=/ status=200", f"{at(3000)} user=e path=/ status=200",
        f"{at(3000)} user=f path=/ status=200", f"{at(3000)} user=b path=/x status=200",
    ], 1800, 10),
    ("ties in every list", [
        f"{at(0)} user=zed path=/b status=200", f"{at(60)} user=zed path=/a status=200",
        f"{at(0)} user=amy path=/a status=200", f"{at(60)} user=amy path=/b status=200",
        f"{at(4000)} user=zed path=/c status=200", f"{at(4000)} user=amy path=/c status=200",
        f"{at(9000)} user=bob path=/c status=200", f"{at(9060)} user=bob path=/b status=200",
        f"{at(20000)} user=bob path=/a status=200",
    ], 1800, 2),
    ("users first seen out of id order", [
        f"{at(50)} user=u3 path=/ status=200", f"{at(10)} user=u1 path=/ status=200",
        f"{at(30)} user=u2 path=/ status=200", f"{at(5000)} user=u1 path=/ status=200",
        f"{at(9000)} user=u3 path=/ status=200", f"{at(9001)} user=u3 path=/ status=200",
    ], 1800, 10),
    ("gap of zero", [
        f"{at(0)} user=a path=/ status=200", f"{at(0)} user=a path=/x status=200", f"{at(0)} user=a path=/ status=200",
        f"{at(1)} user=a path=/ status=200", f"{at(1)} user=b path=/ status=200",
    ], 0, 10),
    ("top zero", [f"{at(0)} user=a path=/ status=200", f"{at(5)} user=b path=/ status=200"], 1800, 0),
    ("nothing but noise", ["# rotated", "", "not a log line", f"{at(0)} user=a path=/"], 1800, 10),
    ("empty", [], 1800, 10),
]

# Seeded logs: (seed, users, keyword arguments of loggen.generate, gap, top).
RANDOM_CASES = [
    (11, 40, dict(span=7200, monitors=((45, "monitor-eu"),), paths=["/", "/a", "/b", "/c", "/d"],
                  same_second=0.25, duplicate=0.25, max_events=25), 1800, 10),
    (12, 60, dict(span=3 * 3600, monitors=((30, "monitor-eu"), (31, "monitor-us")), same_second=0.1,
                  duplicate=0.1, max_events=20), 1800, 5),
    (13, 80, dict(span=4 * 3600, monitors=(), paths=["/", "/a", "/b"], max_events=15), 300, 10),
    (14, 50, dict(span=3600, monitors=((10, "monitor-eu"),), same_second=0.3, duplicate=0.2), 0, 10),
    (15, 120, dict(monitors=((120, "monitor-eu"),), max_events=12), 5000, 50),
    (16, 400, dict(monitors=((60, "monitor-eu"), (75, "monitor-us"))), 1800, 10),
    (17, 300, dict(span=6 * 3600, monitors=((20, "monitor-eu"),), paths=["/", "/a", "/b", "/c", "/d", "/e", "/f"],
                   same_second=0.08, duplicate=0.08), 1800, 25),
]

PROBE = r'''
import io, json, sys, tempfile, os
work, scratch = sys.argv[1], sys.argv[2]
sys.path[:0] = [work, scratch]
import logstat_before as before_pkg
import logstat as after_pkg
import loggen
from verify_cases import EDGE_CASES, RANDOM_CASES
from logstat_before import cli as b_cli, concurrency as b_conc, events as b_events, pages as b_pages, report as b_report, sessions as b_sessions, users as b_users
from logstat import cli as a_cli, concurrency as a_conc, events as a_events, pages as a_pages, report as a_report, sessions as a_sessions, users as a_users
B = dict(cli=b_cli, conc=b_conc, events=b_events, pages=b_pages, report=b_report, sessions=b_sessions, users=b_users)
A = dict(cli=a_cli, conc=a_conc, events=a_events, pages=a_pages, report=a_report, sessions=a_sessions, users=a_users)


def ev(e):
    return [e.ts, e.user, e.path, e.status, e.ms]


def figures(m, lines, gap, top, path):
    events, malformed = m["events"].parse_lines(lines)
    sessions, duplicates = m["sessions"].sessionize(list(events), gap)
    out = {}
    out["sessions"] = [[s.id, s.user, s.number, s.start, s.end, s.duration, [ev(e) for e in s.events],
                        [ev(e) for e in s.page_views]] for s in sessions]
    out["duplicates"] = duplicates
    out["page_stats"] = sorted([k, list(v)] for k, v in m["pages"].page_stats(sessions).items())
    out["top_pages"] = m["pages"].top_pages(m["pages"].page_stats(sessions), top)
    out["entry_pages"] = m["pages"].entry_pages(sessions, top)
    out["exit_pages"] = m["pages"].exit_pages(sessions, top)
    out["slowest_pages"] = m["pages"].slowest_pages(sessions, top, min_views=2)
    out["user_totals"] = [list(row) for row in m["users"].user_totals(sessions)]
    out["top_users"] = m["users"].top_users(sessions, top)
    out["peak"] = list(m["conc"].peak_concurrency(sessions))
    times = sorted({t for s in sessions for t in (s.start - 1, s.start, s.end, s.end + 1)})[:400]
    out["active_at"] = [m["conc"].active_at(sessions, t) for t in times]
    report = m["report"].nightly_report(events, top=top, gap=gap, malformed=malformed)
    out["report"] = report
    out["report_from_lines"] = m["report"].report_from_lines(lines, top=top, gap=gap)
    out["text"] = m["report"].to_text(report)
    for argv in (["report", path, "--top", str(top), "--gap", str(gap)], ["report", path, "--json"],
                 ["sessions", path, "--gap", str(gap)]):
        buffer = io.StringIO()
        code = m["cli"].main(argv, out=buffer)
        out["cli " + " ".join(argv[:1] + argv[2:])] = [code, buffer.getvalue()]
    return json.loads(json.dumps(out))


def compare(name, lines, gap, top):
    path = os.path.join(scratch, "case.log")
    with open(path, "w", encoding="utf-8") as stream:
        stream.write("\n".join(lines) + "\n")
    want = figures(B, lines, gap, top, path)
    try:
        got = figures(A, lines, gap, top, path)
    except Exception as error:
        return f"{name}: {type(error).__name__}: {error}"
    for key in want:
        if got.get(key) != want[key]:
            return f"{name} (gap {gap}, top {top}): {key} differs from what the original code gives"
    return None


problems = []
for name, lines, gap, top in EDGE_CASES:
    problems.append(compare(name, lines, gap, top))
for seed, users, kwargs, gap, top in RANDOM_CASES:
    problems.append(compare(f"seeded log {seed}", loggen.generate(seed, users, **kwargs), gap, top))
problems = [p for p in problems if p]
print(json.dumps(problems))
'''

TIMED = r'''
import io, sys, time
sys.path.insert(0, sys.argv[1])
from logstat.cli import main
start = time.perf_counter()
out = io.StringIO()
main(["report", sys.argv[2], "--json"], out=out)
took = time.perf_counter() - start
sys.stdout.write(f"{took:.3f}\n" + out.getvalue())
'''


def timed_run(ctx, package_root, script, log, timeout):
    """(seconds, JSON) of the report of the big log, or (None, reason)."""
    try:
        result = subprocess.run([ctx.python, str(script), str(package_root), str(log)], cwd=package_root,
                                capture_output=True, text=True, encoding="utf-8", timeout=timeout,
                                stdin=subprocess.DEVNULL)
    except subprocess.TimeoutExpired:
        return None, f"took more than {timeout:.0f} s"
    if result.returncode != 0:
        return None, "failed:\n" + result.stderr[-2000:]
    took, _, report = result.stdout.partition("\n")
    return float(took), report


def verify(ctx):
    # The visible tests, the sample day and its pinned report, as they were given.
    ctx.tests_kept(*TESTS)
    for rel in DATA:
        ctx.write(rel, ctx.fixture_text(rel))
    ctx.passes([ctx.python, "-m", "unittest"])

    scratch = pathlib.Path(tempfile.mkdtemp(prefix="logperf-"))
    try:
        shutil.copy(ctx.task_dir / "loggen.py", scratch / "loggen.py")
        (scratch / "verify_cases.py").write_text(
            f"EDGE_CASES = {EDGE_CASES!r}\nRANDOM_CASES = {RANDOM_CASES!r}\n", encoding="utf-8")
        shutil.copytree(ctx.fixture / "logstat", scratch / "logstat_before", ignore=shutil.ignore_patterns("__pycache__"))
        (scratch / "probe.py").write_text(PROBE, encoding="utf-8")

        # Every figure, list and order the same as the original code gives, on edge cases and seeded logs.
        result = subprocess.run([ctx.python, str(scratch / "probe.py"), str(ctx.work), str(scratch)], cwd=scratch,
                                capture_output=True, text=True, encoding="utf-8", timeout=600, stdin=subprocess.DEVNULL)
        ctx.check(result.returncode == 0, "comparing with the original code failed:\n" + result.stderr[-2000:])
        problems = json.loads(result.stdout.strip().splitlines()[-1])
        ctx.check(not problems, "the output changed:\n" + "\n".join(problems[:8]))

        # A busy day, against the reference solution's time on this machine.
        import importlib.util
        spec = importlib.util.spec_from_file_location("loggen_bench", scratch / "loggen.py")
        loggen = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(loggen)
        log = scratch / "busy-day.log"
        lines = loggen.generate(BIG_SEED, BIG_USERS)
        log.write_text("\n".join(lines) + "\n", encoding="utf-8")
        reference = scratch / "reference"
        shutil.copytree(ctx.fixture / "logstat", reference / "logstat", ignore=shutil.ignore_patterns("__pycache__"))
        for name in REFERENCE_FILES:
            shutil.copy(ctx.task_dir / "solution" / "logstat" / name, reference / "logstat" / name)
        script = scratch / "timed.py"
        script.write_text(TIMED, encoding="utf-8")
        runs = [timed_run(ctx, reference, script, log, 300) for _ in range(2)]
        ctx.check(all(took is not None for took, _ in runs), f"the reference run failed: {runs[0][1][:500]}")
        reference_time = min(took for took, _ in runs)
        expected = runs[0][1]
        limit = max(10 * reference_time, 5.0)
        took, report = timed_run(ctx, ctx.work, script, log, limit + 30)
        ctx.check(took is not None, f"the report of a day of {len(lines):,} log lines {report}")
        ctx.check(report == expected, f"the report of a day of {len(lines):,} log lines changed")
        ctx.check(took <= limit, f"the report of a day of {len(lines):,} log lines took {took:.1f} s; "
                                 f"the limit is {limit:.1f} s (10 times a fast version's {reference_time:.2f} s)")
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
