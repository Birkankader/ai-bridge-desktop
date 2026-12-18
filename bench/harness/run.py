"""Harness benchmark: AI Bridge's built-in agent (aib) and OpenCode on the same coding tasks.

    bash ./scripts/build.sh harness-bench [options]      (or: python bench/harness/run.py [options])

Every run starts from a fresh copy of a task's fixture in the temp folder, outside any repository,
gives the task's prompt to one harness, then grades what it left with the task's hidden checks.
The key comes from AIB_BENCH_API_KEY; the model and gateway from an AI Bridge provider profile
(the active one unless --profile says otherwise) or from --endpoint/--protocol/--model.
See README.md beside this file.
"""

import argparse
import concurrent.futures
import datetime
import fnmatch
import json
import os
import pathlib
import platform
import queue
import shutil
import stat
import subprocess
import threading
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import checks  # noqa: E402
import harnesses  # noqa: E402
import report  # noqa: E402

TASKS = HERE / "tasks"
REPO_ROOT = HERE.parent.parent

GIT_IDENTITY = {
    "GIT_AUTHOR_NAME": "Benchmark", "GIT_AUTHOR_EMAIL": "bench@example.com",
    "GIT_COMMITTER_NAME": "Benchmark", "GIT_COMMITTER_EMAIL": "bench@example.com",
    "GIT_AUTHOR_DATE": "2026-01-01T00:00:00Z", "GIT_COMMITTER_DATE": "2026-01-01T00:00:00Z",
}

WARMUP_FILES = {
    "notes.md": "# Warm-up\n\nThe word is mango.\n",
    "a.py": "def add(a, b):\n    return a + b\n",
    "b.js": "module.exports = (a, b) => a + b;\n",
    "c.rs": "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
}
WARMUP_PROMPT = "Read notes.md, a.py, b.js and c.rs, then answer with the word from notes.md only."


def load_tasks(selection):
    names = sorted(p.name for p in TASKS.iterdir() if (p / "task.json").is_file())
    if selection and selection != "all":
        wanted = []
        for pattern in selection.split(","):
            matched = [n for n in names if fnmatch.fnmatch(n, pattern.strip())]
            if not matched:
                raise SystemExit(f"No task matches {pattern!r}. Tasks: {', '.join(names)}")
            wanted += [n for n in matched if n not in wanted]
        names = wanted
    tasks = []
    for name in names:
        spec = json.loads((TASKS / name / "task.json").read_text(encoding="utf-8"))
        spec["id"] = name
        spec["dir"] = TASKS / name
        tasks.append(spec)
    return tasks


def git(work, *args):
    env = dict(os.environ, **GIT_IDENTITY)
    return subprocess.run(["git", *args], cwd=work, env=env, check=True, capture_output=True, text=True).stdout


def remove_tree(path):
    """Delete a folder, Git's read-only object files included."""
    path = pathlib.Path(path)
    if not path.exists():
        return

    def retry(function, name, *_):
        try:
            os.chmod(name, stat.S_IWRITE)
            function(name)
        except OSError:
            pass

    if sys.version_info >= (3, 12):
        shutil.rmtree(path, onexc=retry)
    else:
        shutil.rmtree(path, onerror=retry)


def copy_tree(source, target):
    shutil.copytree(source, target, dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns(*checks.SKIPPED_DIRS, "*.pyc"))


def prepare_work(task, work):
    """A fresh copy of the fixture as a Git repository with one commit, as a project usually is,
    then the task's uncommitted changes (`pending`) on top.

    Every work tree is its own repository, so neither harness looks above it for rule files.
    The identity is set in the repository: the harnesses' homes have no Git configuration.
    Returns the id of the first commit."""
    copy_tree(task["dir"] / "repo", work)
    git(work, "init", "-q", "-b", "main")
    for key, value in (("user.name", "Benchmark"), ("user.email", "bench@example.com"),
                       ("core.autocrlf", "false"), ("commit.gpgsign", "false")):
        git(work, "config", key, value)
    git(work, "add", "-A")
    git(work, "commit", "-q", "-m", "Initial commit")
    initial = git(work, "rev-parse", "HEAD").strip()
    pending = task.get("pending")
    if pending:
        copy_tree(task["dir"] / pending, work)
    return initial


def apply_solution(task, work):
    solution = task["dir"] / "solution"
    if solution.is_dir():
        shutil.copytree(solution, work, dirs_exist_ok=True, ignore=shutil.ignore_patterns("ANSWER.txt"))
    solve = task["dir"] / "solve.py"
    if solve.is_file():
        namespace = {}
        exec(compile(solve.read_text(encoding="utf-8"), str(solve), "exec"), namespace)
        namespace["apply"](pathlib.Path(work))
    answer = solution / "ANSWER.txt"
    return answer.read_text(encoding="utf-8") if answer.is_file() else ""


def grade(task, work, answer, initial, scratch):
    """Run the hidden checks on a copy, so the agent's own tree stays as it left it."""
    graded = pathlib.Path(tempfile.mkdtemp(prefix="graded-", dir=scratch))
    remove_tree(graded)
    shutil.copytree(work, graded, ignore=shutil.ignore_patterns("target", "node_modules", "__pycache__"))
    try:
        return checks.run_verifier(task["dir"], graded, answer, initial_commit=initial)
    finally:
        remove_tree(graded)


def tree_diff(task, work):
    """What the agent changed, as a unified diff against the starting files."""
    import difflib
    ctx = checks.Context(task["dir"], work, "")
    start = ctx.starting_tree()
    out = []
    for rel in sorted(set(start) | set(checks.tree_files(work))):
        before = start.get(rel)
        path = pathlib.Path(work) / rel
        try:
            after = path.read_text(encoding="utf-8") if path.is_file() else None
        except UnicodeDecodeError:
            after = "<binary>\n"
        if before is not None and after is not None and checks.normalized(before) == checks.normalized(after):
            continue
        out += difflib.unified_diff(checks.normalized(before or "").splitlines(True),
                                    checks.normalized(after or "").splitlines(True),
                                    f"a/{rel}" if before is not None else "/dev/null",
                                    f"b/{rel}" if after is not None else "/dev/null")
    return "".join(out)


BUILD_OUTPUTS = ("target", "node_modules", "__pycache__")


def save_work(work, archive):
    """The tree the agent left, its Git history included, so the run can be graded again."""
    import zipfile
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as handle:
        for path in sorted(pathlib.Path(work).rglob("*")):
            rel = path.relative_to(work)
            if path.is_file() and not any(part in BUILD_OUTPUTS for part in rel.parts):
                handle.write(path, rel.as_posix())


def rebuild_work(task, run_dir, work):
    """The run's tree again: from work.zip, or else the starting tree with changes.diff applied.
    Returns the initial commit, or None when the tree cannot be rebuilt."""
    import zipfile
    archive = run_dir / "work.zip"
    if archive.is_file():
        with zipfile.ZipFile(archive) as handle:
            handle.extractall(work)
        return git(work, "rev-list", "--max-parents=0", "HEAD").strip().splitlines()[-1]
    if task.get("git"):
        return None  # the diff has no commits in it
    initial = prepare_work(task, work)
    diff = run_dir / "changes.diff"
    if diff.is_file() and diff.stat().st_size:
        text = diff.read_bytes().replace(b"\r\n", b"\n")  # an older run wrote it with Windows line ends
        # The diff was made from text with Unix line ends; the files it touches get them too.
        for line in text.decode("utf-8", "replace").splitlines():
            if line.startswith(("--- a/", "+++ b/")):
                path = work / line[6:]
                if path.is_file():
                    path.write_bytes(path.read_bytes().replace(b"\r\n", b"\n"))
        applied = subprocess.run(["git", "apply", "--whitespace=nowarn", "-"], cwd=work, input=text,
                                 capture_output=True, env=dict(os.environ, **GIT_IDENTITY))
        if applied.returncode != 0:
            return None
    return initial


def recount_usage(record, run_dir):
    """Read an OpenCode run's usage again from its saved session, as the current parser counts it."""
    session = run_dir / "opencode.session.json"
    if record["harness"] != "opencode" or not session.is_file():
        return False
    metrics = harnesses.Metrics()
    harnesses.OpenCode.parse_export(session, metrics)
    keys = ("inputTokens", "cachedTokens", "cacheWriteTokens", "outputTokens", "reasoningTokens", "cost")
    if all(record.get(key) == metrics[key] for key in keys):
        return False
    record.update({key: metrics[key] for key in keys})
    return True


def regrade(results_dir):
    out = pathlib.Path(results_dir)
    results_path = out / "results.jsonl"
    records = [json.loads(line) for line in results_path.read_text(encoding="utf-8").splitlines() if line.strip()]
    tasks = {task["id"]: task for task in load_tasks("*")}
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="aib-bench-regrade-"))
    changed = skipped = recounted = 0
    try:
        for index, record in enumerate(records):
            task = tasks.get(record["task"])
            run_dir = out / "runs" / record["task"] / f"{record['harness']}-{record['rep']}"
            if recount_usage(record, run_dir):
                recounted += 1
            work = scratch / f"work-{index}"
            initial = rebuild_work(task, run_dir, work) if task else None
            if initial is None:
                skipped += 1
                print(f"kept   {record['task']:<22} {record['harness']:<8} #{record['rep']}: its tree cannot be rebuilt")
                continue
            answer_path = run_dir / "answer.txt"
            answer = answer_path.read_text(encoding="utf-8") if answer_path.is_file() else ""
            passed, reason = grade(task, work, answer, initial, scratch)
            if (passed, reason) != (record["passed"], record["reason"]):
                changed += 1
                print(f"{'pass' if passed else 'FAIL':<6} {record['task']:<22} {record['harness']:<8} #{record['rep']}:"
                      f" was {'pass' if record['passed'] else 'FAIL'} ({record['reason'][:60]})")
                record["passed"], record["reason"] = passed, reason
            remove_tree(work)
    finally:
        remove_tree(scratch)
    if changed or recounted:
        stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
        shutil.copyfile(results_path, out / f"results.before-regrade-{stamp}.jsonl")
        results_path.write_text("".join(json.dumps(record) + "\n" for record in records), encoding="utf-8")
    print(f"{changed} runs graded differently, {skipped} kept as they were, usage counted again in {recounted}.")
    print(f"Report: {report.write_report(out)}")
    return 0


def self_test(tasks):
    """Each task's checks must fail on the untouched fixture and pass on its reference solution."""
    failures = 0
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="aib-bench-selftest-"))
    try:
        for task in tasks:
            results = []
            for solved in (False, True):
                work = scratch / f"{task['id']}-{int(solved)}"
                initial = prepare_work(task, work)
                answer = apply_solution(task, work) if solved else ""
                passed, message = grade(task, work, answer, initial, scratch)
                results.append((passed, message))
            ok = not results[0][0] and results[1][0]
            failures += not ok
            print(f"{'ok  ' if ok else 'FAIL'} {task['id']:<22} untouched: {results[0][1][:70]!r}; solution: {results[1][1][:70]!r}")
    finally:
        remove_tree(scratch)
    print(f"\n{len(tasks) - failures}/{len(tasks)} tasks check correctly.")
    return 1 if failures else 0


def parse_prices(text):
    parts = [float(part) for part in text.split(",")]
    if len(parts) != 4 or any(part < 0 for part in parts):
        raise argparse.ArgumentTypeError("four numbers: input, output, cache read, cache write")
    return parts


def saved_user_variable(name):
    """A user variable saved with `setx` after this shell started (Windows only)."""
    if os.name != "nt":
        return ""
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Environment") as key:
            return str(winreg.QueryValueEx(key, name)[0])
    except OSError:
        return ""


def machine():
    return f"{platform.system()} {platform.release()} {platform.machine()}, {os.cpu_count()} CPUs, Python {platform.python_version()}"


def main(argv=None):
    parser = argparse.ArgumentParser(description="Benchmark AI Bridge's built-in agent against OpenCode.")
    parser.add_argument("--harness", default="aib,opencode", help="aib, opencode or both (default)")
    parser.add_argument("--tasks", default="all", help="task names or patterns, comma separated (default: all)")
    parser.add_argument("--reps", type=int, default=3, help="runs of each task per harness (default 3)")
    parser.add_argument("--out", help="results folder (default: ignore/harness-bench/<time>)")
    parser.add_argument("--aib", default=harnesses.default_aib(), help="aib.exe, or ai-bridge-agent-tools.exe (default: the installed app's)")
    parser.add_argument("--opencode", default=harnesses.default_opencode(), help="the opencode program")
    parser.add_argument("--profile", help="AI Bridge provider profile to copy the model setup from (default: the active one)")
    parser.add_argument("--protocol", choices=sorted(harnesses.PROTOCOLS), help="with --endpoint and --model: no AI Bridge profile is read")
    parser.add_argument("--endpoint", help="the full endpoint URL, as an AI Bridge profile names it")
    parser.add_argument("--model", help="the model (overrides the profile's)")
    parser.add_argument("--side-model", help="the small model for summaries and titles (overrides the profile's)")
    parser.add_argument("--reasoning-effort", help="overrides the profile's reasoning effort")
    parser.add_argument("--timeout-scale", type=float, default=1.0, help="multiply every task's time limit")
    parser.add_argument("--prices", metavar="IN,OUT,READ,WRITE", type=parse_prices,
                        help="dollars per million tokens (input, output, cache read, cache write);"
                             " the report then estimates each harness's cost from its tokens")
    parser.add_argument("--jobs", type=int, default=1, help="runs at a time, each with a home of its own (default 1;"
                        " more is faster but every run's time then includes the others' load)")
    parser.add_argument("--no-warmup", action="store_true", help="skip the untimed first run of each harness")
    parser.add_argument("--keep-work", action="store_true", help="keep the work trees and homes in the temp folder")
    parser.add_argument("--self-test", action="store_true", help="check every task's checks against its fixture and reference solution, no model")
    parser.add_argument("--report", metavar="DIR", help="only write report.md again from DIR/results.jsonl")
    parser.add_argument("--regrade", metavar="DIR", help="grade every run in DIR again with the tasks' current checks"
                        " (after a check was fixed), then write report.md again")
    parser.add_argument("--list", action="store_true", help="list the tasks")
    args = parser.parse_args(argv)
    sys.stdout.reconfigure(line_buffering=True)  # progress shows as it happens, also through a pipe

    if args.regrade:
        return regrade(args.regrade)
    if args.report:
        print(report.write_report(args.report))
        return 0
    tasks = load_tasks(args.tasks)
    if args.list:
        for task in tasks:
            print(f"{task['id']:<22} {task.get('kind', ''):<9} {task.get('language', ''):<11} {task['title']}")
        return 0
    if args.self_test:
        return self_test(tasks)

    key = os.environ.get(harnesses.KEY_VARIABLE, "") or saved_user_variable(harnesses.KEY_VARIABLE)
    if not key:
        raise SystemExit(f"Set {harnesses.KEY_VARIABLE} to the gateway's API key first (on Windows `setx` works too);"
                         " it is passed only to the two harnesses.")
    if args.endpoint or args.protocol:
        if not (args.endpoint and args.protocol and args.model):
            raise SystemExit("--endpoint needs --protocol and --model.")
        provider = harnesses.Provider(args.protocol, args.endpoint, args.model, args.side_model,
                                      args.reasoning_effort, source="the command line")
    else:
        provider = harnesses.provider_from_ai_bridge(args.profile)
        provider.model = args.model or provider.model
        provider.side_model = args.side_model or provider.side_model
        provider.reasoning_effort = args.reasoning_effort or provider.reasoning_effort

    names = [name.strip() for name in args.harness.split(",") if name.strip()]
    for name in names:
        if name not in harnesses.HARNESSES:
            raise SystemExit(f"Unknown harness {name!r}: aib or opencode.")

    started = datetime.datetime.now()
    out = pathlib.Path(args.out) if args.out else REPO_ROOT / "ignore" / "harness-bench" / started.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="aib-bench-"))
    programs = {"aib": args.aib, "opencode": args.opencode}
    if args.jobs < 1:
        raise SystemExit("--jobs must be at least 1.")
    workers = []  # one set of homes per run at a time: two runs never share a harness's home
    for worker in range(args.jobs):
        runners = {}
        for name in names:
            home = scratch / "homes" / (name if args.jobs == 1 else f"{name}-{worker}")
            runner = harnesses.HARNESSES[name](programs[name], provider, key, home)
            runner.prepare_home()
            runners[name] = runner
        workers.append(runners)
    runners = workers[0]

    meta = {
        "started": started.isoformat(timespec="seconds"),
        "reps": args.reps,
        "provider": provider.public(),
        "versions": {name: runner.version() for name, runner in runners.items()},
        "programs": {name: str(runner.program) for name, runner in runners.items()},
        "machine": machine(),
        "taskOrder": [task["id"] for task in tasks],
        "timeoutScale": args.timeout_scale,
        "jobs": args.jobs,
        "prices": args.prices,
    }
    (out / "meta.json").write_text(json.dumps(meta, indent=2), encoding="utf-8")
    print(f"Results: {out}")
    for name, runner in runners.items():
        print(f"  {runner.label}: {meta['versions'][name]}")
    print(f"  Model: {provider.model} ({provider.protocol}), from {provider.source}")

    try:
        return run_all(args, tasks, workers, out, scratch)
    except harnesses.WrongFolder as error:
        print(f"\nStopped: {error}. Check that folder for changes the agent made.")
        return 1
    finally:
        if not args.keep_work:
            remove_tree(scratch)
        else:
            print(f"Work trees and homes kept in {scratch}")


def run_all(args, tasks, workers, out, scratch):
    """The warm-up of each home, then every task's runs in alternating order, `--jobs` at a time."""
    if not args.no_warmup:
        for worker, runners in enumerate(workers):
            for name, runner in runners.items():
                suffix = name if len(workers) == 1 else f"{name}-{worker}"
                work = scratch / "warmup" / suffix
                work.mkdir(parents=True)
                for rel, text in WARMUP_FILES.items():
                    (work / rel).write_text(text, encoding="utf-8")
                git(work, "init", "-q")
                logs = out / "warmup" / suffix
                logs.mkdir(parents=True, exist_ok=True)
                code, seconds, timed_out, metrics = runner.run(work, WARMUP_PROMPT, 600, logs)
                state = "timed out" if timed_out else f"exit {code}"
                print(f"  warm-up {runner.label} ({suffix}): {state}, {seconds:.1f} s, answer {metrics['answer'].strip()[:40]!r}")
                if code != 0 or "mango" not in metrics["answer"].lower():
                    print(f"    The warm-up did not answer as expected; see {logs}. Stopping.")
                    return 1

    jobs = []
    for rep in range(1, args.reps + 1):
        for index, task in enumerate(tasks):
            # Alternate which harness goes first, so drift in the gateway's load hits both alike.
            names = list(workers[0]) if (rep + index) % 2 == 0 else list(reversed(workers[0]))
            jobs += [(rep, task, name) for name in names]
    results_path = out / "results.jsonl"
    lock = threading.Lock()
    free = queue.Queue()
    for worker in range(len(workers)):
        free.put(worker)
    done = [0]

    def one(rep, task, name):
        worker = free.get()
        try:
            runner = workers[worker][name]
            run_dir = out / "runs" / task["id"] / f"{name}-{rep}"
            run_dir.mkdir(parents=True, exist_ok=True)
            work = scratch / "work" / f"{task['id']}-{name}-{rep}"
            initial = prepare_work(task, work)
            timeout = task.get("timeout", 600) * args.timeout_scale
            code, seconds, timed_out, metrics = runner.run(work, task["prompt"], timeout, run_dir)
            passed, reason = grade(task, work, metrics["answer"], initial, scratch)
            (run_dir / "answer.txt").write_text(metrics["answer"], encoding="utf-8")
            (run_dir / "changes.diff").write_text(tree_diff(task, work), encoding="utf-8", newline="\n")
            save_work(work, run_dir / "work.zip")
            record = {
                "task": task["id"], "kind": task.get("kind"), "harness": name, "rep": rep,
                "passed": passed, "reason": reason, "exitCode": code, "timedOut": timed_out,
                "seconds": round(seconds, 2),
                **{k: metrics[k] for k in harnesses.Metrics.KEYS},
                "status": metrics["status"], "error": metrics["error"], "sessionId": metrics["sessionId"],
            }
            with lock:
                with open(results_path, "a", encoding="utf-8") as handle:
                    handle.write(json.dumps(record) + "\n")
                done[0] += 1
                mark = "pass" if passed else "FAIL"
                print(f"[{done[0]}/{len(jobs)}] {task['id']:<24} {runner.label:<9} #{rep} {mark} {seconds:6.1f} s "
                      f"{metrics['requests']:>3} req {metrics['inputTokens'] + metrics['outputTokens']:>9,} tok"
                      + ("" if passed else f"  ({'timed out' if timed_out else reason[:70]})"))
            if not args.keep_work:
                remove_tree(work)
        finally:
            free.put(worker)

    with concurrent.futures.ThreadPoolExecutor(max_workers=len(workers)) as pool:
        futures = [pool.submit(one, *job) for job in jobs]
        try:
            for future in concurrent.futures.as_completed(futures):
                future.result()
        except BaseException:
            for future in futures:
                future.cancel()
            raise
    print(f"\nReport: {report.write_report(out)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
