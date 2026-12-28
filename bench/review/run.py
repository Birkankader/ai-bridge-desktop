"""Review benchmark: the app's review of a pull request on changes whose defects are known.

    bash ./scripts/build.sh review-bench [options]

Every run makes a fresh Git repository of a case in the temp folder, has `ai-bridge-agent-tools
review` review it through the same steps as a pull request in the app, and holds the result against
what was planted. The key comes from AIB_BENCH_API_KEY; the model and gateway from an AI Bridge
provider profile (the active one unless --profile says otherwise) or from --endpoint, --protocol and
--model. See README.md beside this file.
"""

import argparse
import concurrent.futures
import datetime
import fnmatch
import json
import os
import pathlib
import queue
import shutil
import subprocess
import sys
import tempfile
import threading

HERE = pathlib.Path(__file__).resolve().parent
REPO_ROOT = HERE.parent.parent

import grading  # noqa: E402
import summary  # noqa: E402

# The harness benchmark's own modules: how a home, a provider and a process are set up. Its folder
# goes in front only now, so its run.py is `run` and this folder's modules stay the ones above.
sys.path.insert(0, str(HERE.parent / "harness"))

import harnesses  # noqa: E402
import run as harness_run  # noqa: E402

CASES = HERE / "cases"
# The key the core keeps a local review under (`handlers/atlassian_review_local.rs`).
REVIEW_KEY = "LOCAL/change/1"


def load_cases(selection):
    names = sorted(path.parent.name for path in CASES.glob("*/case.json"))
    if selection != "all":
        wanted = []
        for pattern in selection.split(","):
            matched = fnmatch.filter(names, pattern.strip())
            if not matched:
                raise SystemExit(f"No case matches {pattern!r}. Cases: {', '.join(names)}")
            wanted += [name for name in matched if name not in wanted]
        names = wanted
    return [grading.load_case(CASES / name) for name in names]


def commit(work, files, message):
    for path, text in files.items():
        target = work / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8", newline="\n")
    harness_run.git(work, "add", "-A")
    harness_run.git(work, "commit", "-q", "-m", message)
    return harness_run.git(work, "rev-parse", "HEAD").strip()


def earlier_review(case, reviewed):
    """The app's review of the commit before the fix, as its file keeps one."""
    files = grading.tree(case, "change")
    drafts = []
    for finding in case["earlier"]:
        line = grading.lines_of(files[finding["path"]], finding["at"]).start
        drafts.append({
            "id": finding["id"], "severity": finding["severity"], "text": finding["text"],
            "code": files[finding["path"]].split("\n")[line - 1].strip(),
            "anchor": {"path": finding["path"], "line": line, "lineType": "ADDED", "fileType": "TO"},
        })
    review = {"commit": reviewed, "source": "agent", "agent": "code-reviewer", "score": 35, "verdict": "changes",
              "summary": "", "drafts": drafts, "reviewedAt": "2026-01-01T00:00:00.000Z"}
    return {"schemaVersion": 1, "reviews": {REVIEW_KEY: review}}


def prepare(case, folder):
    """The case as a repository with its base on `main` and the change on a branch that is checked
    out, and beside it what the pull request says and the review before, when the case has one."""
    work = folder / "change"
    work.mkdir(parents=True)
    harness_run.git(work, "init", "-q", "-b", "main")
    for name, value in (("user.name", "Benchmark"), ("user.email", "bench@example.com"),
                        ("core.autocrlf", "false"), ("commit.gpgsign", "false")):
        harness_run.git(work, "config", name, value)
    commit(work, grading.tree(case, "base"), "Initial commit")
    harness_run.git(work, "switch", "-q", "-c", "change")
    reviewed = commit(work, grading.tree(case, "change"), case["title"])
    if case.get("earlier"):
        (folder / "reviews.json").write_text(json.dumps(earlier_review(case, reviewed)), encoding="utf-8")
        commit(work, grading.tree(case, "fix"), "Answer the review")
    said = {"title": case["title"], "description": case["description"]}
    (folder / "pull-request.json").write_text(json.dumps(said), encoding="utf-8")
    return work


def review(program, env, case, rep, folder, kept, options):
    """One review of a case, graded: the line results.jsonl gets."""
    work = prepare(case, folder)
    kept.mkdir(parents=True, exist_ok=True)
    args = [str(program), "review", "--cwd", str(work), "--base", "main", "--reviews", str(folder / "reviews.json"),
            "--pull-request", str(folder / "pull-request.json")] + (["--diff-only"] if options.diff_only else [])
    out, errors = kept / "answer.json", kept / "stderr.txt"
    code, seconds, timed_out = harnesses.run_process(args, folder, env, options.timeout * 60, out, errors)
    record = {"case": case["id"], "rep": rep, "expect": case["expect"], "seconds": round(seconds, 1)}
    if code != 0:
        lines = [line for line in errors.read_text(encoding="utf-8", errors="replace").splitlines()
                 if line.strip() and not line.startswith("step: ")]
        error = f"No review within {options.timeout} minutes." if timed_out else (lines or [f"Exit code {code}."])[-1]
        return record | {"ok": False, "error": error}
    answer = json.loads(out.read_text(encoding="utf-8"))
    found = answer["review"]
    return record | {
        "ok": True, "turns": answer["turns"], "usage": answer["usage"],
        **{name: found.get(name) for name in ("score", "verdict", "counts", "reviewers", "audited", "auditCutShort",
                                              "models", "heldBack")},
        "grade": grading.grade(case, found),
    }


def one_line(record):
    name = f"{record['case']:<20} #{record['rep']}  {record['seconds'] / 60:4.1f} min"
    if not record["ok"]:
        return f"{name}  FAILED: {record['error'][:140]}"
    grade = record["grade"]
    parts = [f"{record['score']:>3} {record['verdict']:<7}", "verdict right" if grade["verdictRight"] else "VERDICT WRONG"]
    parts += [f"{each['id']}: {each['outcome']}" for each in grade["defects"]]
    parts += [f"finding {each['id']}: {each['outcome']}" for each in grade["earlier"]]
    if grade["falseAlarms"]:
        parts.append(f"{len(grade['falseAlarms'])} false alarm(s)")
    return f"{name}  " + ", ".join(parts)


def built_program():
    name = "ai-bridge-agent-tools" + (".exe" if os.name == "nt" else "")
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR") or REPO_ROOT / "desktop" / "target")
    return target / "release" / name


def parse(argv):
    parser = argparse.ArgumentParser(prog="build.sh review-bench", description="Measure the app's review of pull requests on changes whose defects are known.")
    parser.add_argument("--cases", default="all", help="case names or patterns, comma separated (default: all)")
    parser.add_argument("--reps", type=int, default=1, help="reviews of each case (default 1; 3 or more to compare two versions)")
    parser.add_argument("--jobs", type=int, default=3, help="reviews at a time (default 3); each starts two reviewers or more")
    parser.add_argument("--timeout", type=int, default=45, help="minutes a review may take (default 45)")
    parser.add_argument("--diff-only", action="store_true", help="review the diff alone, as the app does when the agent cannot")
    parser.add_argument("--out", help="results folder (default: ignore/review-bench/<time>)")
    parser.add_argument("--against", metavar="DIR", help="an earlier results folder to set beside this one in the report")
    parser.add_argument("--program", help="the ai-bridge-agent-tools to measure (default: the one built from this checkout)")
    parser.add_argument("--profile", help="AI Bridge provider profile to copy the model setup from (default: the active one)")
    parser.add_argument("--protocol", choices=sorted(harnesses.PROTOCOLS), help="with --endpoint and --model: no profile is read")
    parser.add_argument("--endpoint", help="the full endpoint URL, as a profile names it")
    parser.add_argument("--model", help="the model (overrides the profile's)")
    parser.add_argument("--reasoning-effort", help="overrides the profile's reasoning effort")
    parser.add_argument("--keep-work", action="store_true", help="keep the repositories and homes in the temp folder")
    parser.add_argument("--self-test", action="store_true", help="check the cases and the grading, no model")
    parser.add_argument("--report", metavar="DIR", help="only write report.md again from DIR (with --against to compare)")
    parser.add_argument("--regrade", metavar="DIR", help="grade the kept reviews of DIR again with the cases as they are now")
    parser.add_argument("--list", action="store_true", help="list the cases")
    return parser.parse_args(argv)


def provider_of(options):
    if options.endpoint or options.protocol:
        if not (options.endpoint and options.protocol and options.model):
            raise SystemExit("--endpoint needs --protocol and --model.")
        return harnesses.Provider(options.protocol, options.endpoint, options.model,
                                  reasoning_effort=options.reasoning_effort, source="the command line")
    provider = harnesses.provider_from_ai_bridge(options.profile)
    provider.model = options.model or provider.model
    provider.reasoning_effort = options.reasoning_effort or provider.reasoning_effort
    return provider


def main(argv=None):
    options = parse(argv)
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(encoding="utf-8", errors="replace", line_buffering=True)
    if options.regrade:
        print(f"{summary.regrade(options.regrade)} reviews graded differently.")
        print(f"Report: {summary.write_report(options.regrade, options.against)}")
        return 0
    if options.report:
        print(f"Report: {summary.write_report(options.report, options.against)}")
        return 0
    cases = load_cases(options.cases)
    if options.list:
        for case in cases:
            planted = f"{len(case['defects'])} planted" + (", a review before it" if case.get("earlier") else "")
            print(f"{case['id']:<20} {case['language']:<11} {case['expect']:<6} {planted}: {case['title']}")
        return 0
    if options.self_test:
        wrong = grading.self_test(cases)
        print("\n".join(wrong) or f"{len(cases)} cases are in order.")
        return 1 if wrong else 0

    key = os.environ.get(harnesses.KEY_VARIABLE, "") or harness_run.saved_user_variable(harnesses.KEY_VARIABLE)
    if not key:
        raise SystemExit(f"Set {harnesses.KEY_VARIABLE} to the gateway's API key first; it is passed only to the reviews.")
    if options.jobs < 1 or options.reps < 1:
        raise SystemExit("--jobs and --reps must be at least 1.")
    source = pathlib.Path(options.program) if options.program else built_program()
    if not source.is_file():
        raise SystemExit(f"{source} is missing: run this through `bash ./scripts/build.sh review-bench`, which builds it.")
    provider = provider_of(options)

    started = datetime.datetime.now()
    out = pathlib.Path(options.out) if options.out else REPO_ROOT / "ignore" / "review-bench" / started.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    if (out / "results.jsonl").exists():
        raise SystemExit(f"{out} already holds results.")
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="aib-review-bench-"))
    try:
        # A copy, so a build meanwhile neither fails on the running program nor changes it halfway.
        # The reviewers are this same program: the core looks for it beside the one that runs.
        program = scratch / "program" / ("ai-bridge-agent-tools" + source.suffix)
        program.parent.mkdir()
        shutil.copy2(source, program)
        homes = queue.Queue()
        for worker in range(options.jobs):
            home = harnesses.AiBridge(str(program), provider, key, scratch / "homes" / str(worker))
            home.prepare_home()
            homes.put(home)
        version = home.version()
        meta = {
            "started": started.isoformat(timespec="seconds"), "version": version,
            "commit": harness_run.git(REPO_ROOT, "rev-parse", "--short", "HEAD").strip(),
            "changed": bool(harness_run.git(REPO_ROOT, "status", "--porcelain", "--", "desktop/crates").strip()),
            "provider": {name: value for name, value in provider.public().items() if name != "source"},
            "reps": options.reps, "jobs": options.jobs, "diffOnly": options.diff_only,
        }
        (out / "meta.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")
        print(f"Results: {out}\n{version}, model {provider.model}, {len(cases)} cases x {options.reps}")
        run_all(cases, options, homes, program, out, scratch)
    finally:
        if options.keep_work:
            print(f"Repositories and homes kept in {scratch}")
        else:
            harness_run.remove_tree(scratch)
    print(f"Report: {summary.write_report(out, options.against)}")
    return 0


def run_all(cases, options, homes, program, out, scratch):
    writing = threading.Lock()

    def work(case, rep):
        home = homes.get()
        folder = scratch / "work" / f"{case['id']}-{rep}"
        try:
            record = review(program, home.env, case, rep, folder, out / "runs" / case["id"] / str(rep), options)
        except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
            record = {"case": case["id"], "rep": rep, "expect": case["expect"], "seconds": 0, "ok": False,
                      "error": f"{type(error).__name__}: {error}"}
        finally:
            homes.put(home)
        with writing:
            with open(out / "results.jsonl", "a", encoding="utf-8", newline="\n") as results:
                results.write(json.dumps(record, ensure_ascii=False) + "\n")
            print(one_line(record))
        if not options.keep_work:
            harness_run.remove_tree(folder)

    with concurrent.futures.ThreadPoolExecutor(options.jobs) as pool:
        # Every case once before any a second time, so a run that is stopped still says something.
        waiting = [pool.submit(work, case, rep) for rep in range(1, options.reps + 1) for case in cases]
        try:
            for each in waiting:
                each.result()
        except BaseException:
            pool.shutdown(wait=False, cancel_futures=True)
            raise


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    raise SystemExit(main())
