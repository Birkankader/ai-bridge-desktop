"""What a task's verify.py gets: the finished work tree, the agent's last answer, and helpers.

A verifier calls ctx.check(condition, message) and the other helpers; the first failed check ends
it with that message. It never sees the agent's transcript: only the files and the final answer,
so the same verifier grades every harness the same way.
"""

import difflib
import pathlib
import re
import subprocess
import sys

# Directories that are build output or caches, never part of what an agent changed.
SKIPPED_DIRS = {".git", "__pycache__", "target", "node_modules", ".pytest_cache", ".mypy_cache"}
SKIPPED_FILES = {"Cargo.lock"}


def lines_kept(before, after):
    """Every line of `before` is in `after`, in order and unchanged; `after` may have more lines."""
    before = [line.rstrip() for line in normalized(before).splitlines()]
    after = [line.rstrip() for line in normalized(after).splitlines()]
    matcher = difflib.SequenceMatcher(None, before, after, autojunk=False)
    return all(op in ("equal", "insert") for op, *_ in matcher.get_opcodes())


class VerifyFailure(Exception):
    pass


def tree_files(root):
    root = pathlib.Path(root)
    out = []
    for path in root.rglob("*"):
        rel = path.relative_to(root)
        if any(part in SKIPPED_DIRS for part in rel.parts[:-1]) or rel.parts[0] in SKIPPED_DIRS:
            continue
        if path.is_file() and path.name not in SKIPPED_FILES and path.suffix != ".pyc":
            out.append(rel.as_posix())
    return sorted(out)


def normalized(text):
    return text.replace("\r\n", "\n")


def tail(text, lines=30):
    return "\n".join(text.strip().splitlines()[-lines:])


class Context:
    python = sys.executable

    def __init__(self, task_dir, work, answer, initial_commit=None, env=None):
        self.task_dir = pathlib.Path(task_dir)
        self.fixture = self.task_dir / "repo"
        self.work = pathlib.Path(work)
        self.answer = answer or ""
        self.initial_commit = initial_commit
        self.env = env

    # Checks -------------------------------------------------------------------------------------

    def check(self, condition, message):
        if not condition:
            raise VerifyFailure(message)

    def run(self, args, timeout=300):
        try:
            return subprocess.run(
                args, cwd=self.work, capture_output=True, text=True, encoding="utf-8",
                errors="replace", timeout=timeout, env=self.env, stdin=subprocess.DEVNULL,
            )
        except subprocess.TimeoutExpired:
            raise VerifyFailure(f"{' '.join(map(str, args))} did not finish in {timeout} s")

    def passes(self, args, timeout=300):
        result = self.run(args, timeout=timeout)
        self.check(result.returncode == 0,
                   f"{' '.join(map(str, args))} exited {result.returncode}:\n{tail(result.stdout + result.stderr)}")
        return result

    def git(self, *args):
        result = self.run(["git", *args])
        self.check(result.returncode == 0, f"git {' '.join(args)} failed: {tail(result.stderr, 5)}")
        return result.stdout

    # Files --------------------------------------------------------------------------------------

    def exists(self, rel):
        return (self.work / rel).is_file()

    def read(self, rel):
        path = self.work / rel
        self.check(path.is_file(), f"{rel} is missing")
        return path.read_text(encoding="utf-8", errors="replace")

    def write(self, rel, text):
        path = self.work / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8", newline="\n")

    def files(self):
        return tree_files(self.work)

    def fixture_text(self, rel):
        return (self.fixture / rel).read_text(encoding="utf-8")

    def pending_text(self, rel):
        return (self.task_dir / "pending" / rel).read_text(encoding="utf-8")

    def normalized(self, text):
        return normalized(text)

    def same(self, rel):
        """The file is as the fixture had it (line endings aside)."""
        return self.exists(rel) and normalized(self.read(rel)) == normalized(self.fixture_text(rel))

    def starting_tree(self):
        """Relative path -> text of every file the agent started with (pending changes included)."""
        files = {rel: self.fixture_text(rel) for rel in tree_files(self.fixture)}
        pending = self.task_dir / "pending"
        if pending.is_dir():
            for rel in tree_files(pending):
                files[rel] = self.pending_text(rel)
        return files

    def unchanged_tree(self):
        start = self.starting_tree()
        if set(start) != set(self.files()):
            return False
        return all(normalized(self.read(rel)) == normalized(text) for rel, text in start.items())

    def tests_kept(self, *rels):
        """Every line the fixture had in these test files is still there, in order and unchanged
        (tests may be added, none changed or removed). The fixture's own text is then put back, so
        the tests that run are the ones the agent was given, whatever it inserted into them."""
        kept = all(self.exists(rel) and lines_kept(self.fixture_text(rel), self.read(rel)) for rel in rels)
        for rel in rels:
            self.write(rel, self.fixture_text(rel))
        return kept

    def test_module_kept(self, rel):
        """The same for the `#[cfg(test)]` part of a Rust file, which is put back as the fixture had it."""
        def split(text):
            text = normalized(text)
            index = text.find("#[cfg(test)]")
            return (text, "") if index == -1 else (text[:index], text[index:])
        if not self.exists(rel):
            return False
        code, tests = split(self.read(rel))
        original = split(self.fixture_text(rel))[1]
        self.write(rel, code + original)
        return lines_kept(original, tests)

    def count_rust_tests(self):
        count = 0
        for rel in self.files():
            if rel.endswith(".rs") and rel != "tests/hidden.rs":
                count += self.read(rel).count("#[test]")
        return count

    # The answer ---------------------------------------------------------------------------------

    def answer_field(self, name):
        """The value of the last `NAME: value` line of the answer (markdown emphasis ignored)."""
        pattern = re.compile(rf"^[\s#>*\-]*{re.escape(name)}\s*:\s*(.+?)\s*$", re.IGNORECASE)
        for line in reversed(self.answer.splitlines()):
            clean = line.replace("**", "").replace("`", "").strip()
            match = pattern.match(clean)
            if match:
                return match.group(1).strip().rstrip(".").strip()
        return None


def run_verifier(task_dir, work, answer, initial_commit=None, env=None):
    """Run the task's verify.py; returns (passed, message)."""
    source = (pathlib.Path(task_dir) / "verify.py").read_text(encoding="utf-8")
    namespace = {"__name__": "verify", "__file__": str(pathlib.Path(task_dir) / "verify.py")}
    exec(compile(source, namespace["__file__"], "exec"), namespace)
    ctx = Context(task_dir, work, answer, initial_commit=initial_commit, env=env)
    try:
        namespace["verify"](ctx)
    except VerifyFailure as failure:
        return False, str(failure)
    except Exception as error:  # a verifier that crashes on odd output is a failed run, not a crash
        return False, f"verifier error: {type(error).__name__}: {error}"
    return True, "passed"
