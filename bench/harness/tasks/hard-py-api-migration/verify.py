import ast
import json
import pathlib
import re
import shutil
import subprocess
import tempfile

HIDDEN = '''
import inspect
import unittest

from opsctl import registry


class HiddenRegister(unittest.TestCase):
    def setUp(self):
        self.saved = registry.snapshot()

    def tearDown(self):
        registry.restore(self.saved)

    def test_signature(self):
        params = list(inspect.signature(registry.register).parameters.values())
        self.assertEqual(
            [(p.name, p.kind, p.default) for p in params],
            [("handler", inspect.Parameter.POSITIONAL_OR_KEYWORD, inspect.Parameter.empty),
             ("name", inspect.Parameter.KEYWORD_ONLY, None)],
        )

    def test_name_defaults_to_the_handlers_name(self):
        def hidden_probe(ctx, args):
            return 0

        self.assertIs(registry.register(hidden_probe), hidden_probe)
        self.assertIs(registry.lookup("hidden_probe"), hidden_probe)

    def test_explicit_name(self):
        def probe(ctx, args):
            return 0

        self.assertIs(registry.register(probe, name="hidden-probe"), probe)
        self.assertIs(registry.lookup("hidden-probe"), probe)
        self.assertNotIn("probe", registry.commands())

    def test_handler_as_keyword(self):
        def probe(ctx, args):
            return 0

        registry.register(handler=probe, name="hidden-probe-kw")
        self.assertIs(registry.lookup("hidden-probe-kw"), probe)

    def test_name_is_keyword_only(self):
        def probe(ctx, args):
            return 0

        with self.assertRaises(TypeError):
            registry.register(probe, "hidden-probe-positional")

    def test_duplicates(self):
        def hidden_twice(ctx, args):
            return 0

        registry.register(hidden_twice)
        with self.assertRaises(registry.DuplicateCommand):
            registry.register(hidden_twice)
        with self.assertRaises(registry.DuplicateCommand):
            registry.register(lambda ctx, args: 0, name="hidden_twice")


if __name__ == "__main__":
    unittest.main()
'''

# Imports every module of the package and the example, installs the k8s plugin, and prints the
# registry as {name: what the handler is}; then runs commands and prints what they wrote.
PROBE = r'''
import functools, importlib, inspect, io, json, os, pkgutil, sys
sys.path.insert(0, os.getcwd())
import opsctl
from opsctl import cli, plugins, registry

for info in sorted(pkgutil.walk_packages(opsctl.__path__, "opsctl."), key=lambda info: info.name):
    if info.name != "opsctl.__main__":
        importlib.import_module(info.name)
importlib.import_module("examples.hello_plugin")
plugins.install(importlib.import_module("opsctl.contrib.k8s"))


def describe(handler):
    if isinstance(handler, functools.partial):
        return f"partial({describe(handler.func)}, {handler.args!r}, {sorted(handler.keywords.items())!r})"
    if inspect.ismethod(handler):
        return f"method {handler.__func__.__module__}.{handler.__func__.__qualname__}"
    if inspect.isfunction(handler):
        return f"function {handler.__module__}.{handler.__qualname__}"
    return f"instance of {type(handler).__module__}.{type(handler).__qualname__} {sorted(vars(handler).items())!r}"


runs = []
for argv in json.loads(sys.argv[1]):
    out, err = io.StringIO(), io.StringIO()
    try:
        code = cli.main(argv, out=out, err=err)
    except Exception as error:
        code = f"raised {type(error).__name__}: {error}"
    runs.append([argv, code, out.getvalue(), err.getvalue()])
print(json.dumps({"registry": {name: describe(h) for name, h in registry.commands().items()}, "runs": runs}))
'''

ARGVS = [
    ["help"], ["help", "sync"], ["help", "service-start"], ["help", "ping"], ["status"], ["health"],
    ["--dry-run", "deploy"], ["deploy-status"], ["--dry-run", "rollback"], ["rollback"], ["logs", "api"],
    ["logs-search", "worker", "813"], ["--dry-run", "rotate_logs"], ["--dry-run", "service-stop", "api"],
    ["--dry-run", "restart"], ["--dry-run", "maintenance-off"], ["--dry-run", "db-migrate"], ["db_status"],
    ["db-seed"], ["cache-stats"], ["--dry-run", "cache-clear"], ["user-list-viewers"],
    ["--dry-run", "user-add", "x"], ["workers"], ["--dry-run", "worker-drain"],
    ["ping", "db1.staging.internal", "nowhere"], ["echo", "x", "y"], ["--dry-run", "sync"],
    ["dns", "api.staging.internal"], ["port-check"], ["tls_expiry", "60"], ["version"], ["k8s-pods"],
    ["hello", "Ada"], ["stat"], ["tail", "search"], ["hitrate"],
]


def probe(ctx, root, script):
    result = subprocess.run([ctx.python, str(script), json.dumps(ARGVS)], cwd=root, capture_output=True,
                            text=True, encoding="utf-8", errors="replace", timeout=120, stdin=subprocess.DEVNULL)
    return result


# Calls that pass the name positionally ----------------------------------------------------------

def is_register(node, aliases):
    """register, an alias of it, anything.register, or getattr(anything, "register")."""
    if isinstance(node, ast.Name):
        return node.id in aliases
    if isinstance(node, ast.Attribute):
        return node.attr == "register"
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name) and node.func.id == "getattr":
        return len(node.args) >= 2 and isinstance(node.args[1], ast.Constant) and node.args[1].value == "register"
    return False


def is_partial_of_register(node, aliases):
    if not isinstance(node, ast.Call) or not node.args:
        return False
    func = node.func
    named_partial = (isinstance(func, ast.Name) and func.id == "partial") or (
        isinstance(func, ast.Attribute) and func.attr == "partial")
    return named_partial and is_register(node.args[0], aliases)


def is_text(node):
    if isinstance(node, ast.Constant):
        return isinstance(node.value, str)
    if isinstance(node, ast.JoinedStr):
        return True
    if isinstance(node, ast.BinOp):
        return is_text(node.left) or is_text(node.right)
    return False


def positional_problem(args):
    if any(isinstance(arg, ast.Starred) for arg in args):
        return "unpacks its arguments with *"
    if len(args) > 1:
        return "passes the name as a second positional argument"
    if args and is_text(args[0]):
        return "passes the name positionally first"
    return None


def scan(tree):
    """(line, problem) of every call of register that does not use the new signature."""
    aliases = {"register"}
    for node in ast.walk(tree):
        if isinstance(node, ast.ImportFrom):
            for name in node.names:
                if name.name == "register":
                    aliases.add(name.asname or name.name)
    partials = {}
    changed = True
    while changed:
        changed = False
        for node in ast.walk(tree):
            if isinstance(node, ast.Assign) and len(node.targets) == 1 and isinstance(node.targets[0], ast.Name):
                target = node.targets[0].id
                if target in aliases or target in partials:
                    continue
                value = node.value
                if isinstance(value, ast.BoolOp):
                    value = value.values[0]
                if is_register(value, aliases) or (isinstance(node.value, ast.Call) and is_register(node.value, aliases)):
                    aliases.add(target)
                    changed = True
                elif is_partial_of_register(node.value, aliases):
                    partials[target] = node.value.args[1:]
                    changed = True
    # A call inside `with self.assertRaises(...)` (or pytest.raises) is a test that the old form is refused.
    expected_to_fail = set()
    for node in ast.walk(tree):
        if isinstance(node, (ast.With, ast.AsyncWith)) and any(
                isinstance(item.context_expr, ast.Call) and (
                    (isinstance(item.context_expr.func, ast.Attribute)
                     and item.context_expr.func.attr in ("assertRaises", "assertRaisesRegex", "raises"))
                    or (isinstance(item.context_expr.func, ast.Name) and item.context_expr.func.id == "raises"))
                for item in node.items):
            for statement in node.body:
                expected_to_fail.update(id(inner) for inner in ast.walk(statement))
    problems = []
    for node in ast.walk(tree):
        if not isinstance(node, ast.Call) or id(node) in expected_to_fail:
            continue
        problem = None
        if is_register(node.func, aliases):
            problem = positional_problem(node.args)
        elif isinstance(node.func, ast.Name) and node.func.id in partials:
            problem = positional_problem(partials[node.func.id] + node.args)
        elif is_partial_of_register(node.func, aliases):
            problem = positional_problem(node.func.args[1:] + node.args)
        if problem is None and is_partial_of_register(node, aliases):
            bound = node.args[1:]
            if any(isinstance(arg, ast.Starred) for arg in bound) or any(is_text(arg) for arg in bound) or len(bound) > 1:
                problem = "binds the name positionally in functools.partial"
        if problem:
            problems.append((node.lineno, problem))
    return problems


FENCE = re.compile(r"^```(?:python|py)\s*\n(.*?)^```", re.S | re.M)


def docstring_examples(tree):
    """Lines of docstrings that call register with a string first."""
    out = []
    for node in ast.walk(tree):
        if isinstance(node, (ast.Module, ast.FunctionDef, ast.ClassDef, ast.AsyncFunctionDef)):
            doc = ast.get_docstring(node, clean=False)
            if doc and re.search(r"\b(register|reg|add_command)\(\s*f?[\"']", doc):
                out.append(getattr(node, "lineno", 1))
    return out


def test_names(source):
    return {node.name for node in ast.walk(ast.parse(source))
            if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef)) and node.name.startswith("test")}


def verify(ctx):
    # Every call site, in code, tests, the example and the docs' code blocks.
    for rel in ctx.files():
        if rel.startswith("tests/test_hidden"):
            continue
        if rel.endswith(".py"):
            try:
                tree = ast.parse(ctx.read(rel))
            except SyntaxError as error:
                ctx.check(False, f"{rel} does not parse: {error}")
            for line, problem in scan(tree):
                ctx.check(False, f"{rel}:{line}: a call of register {problem}")
            for line in docstring_examples(tree):
                ctx.check(False, f"{rel}:{line}: a docstring still shows register called with the name first")
        elif rel.endswith(".md"):
            for block in FENCE.findall(ctx.read(rel)):
                try:
                    tree = ast.parse(block)
                except SyntaxError:
                    continue
                for line, problem in scan(tree):
                    ctx.check(False, f"{rel}: a code example calls register in a way that {problem}: line {line} of\n{block}")

    # No test of the original suite was dropped.
    for rel in ("tests/test_registry.py", "tests/test_commands.py", "tests/test_plugins.py"):
        ctx.check(ctx.exists(rel), f"{rel} was removed")
        missing = test_names(ctx.fixture_text(rel)) - test_names(ctx.read(rel))
        ctx.check(not missing, f"{rel} lost tests: {', '.join(sorted(missing))}")

    # The same registry and the same behaviour as the original package.
    scratch = pathlib.Path(tempfile.mkdtemp(prefix="migration-"))
    try:
        script = scratch / "probe.py"
        script.write_text(PROBE, encoding="utf-8")
        original = scratch / "original"
        shutil.copytree(ctx.fixture, original, ignore=shutil.ignore_patterns("__pycache__"))
        before = probe(ctx, original, script)
        ctx.check(before.returncode == 0, f"the probe failed on the original package: {before.stderr[-2000:]}")
        after = probe(ctx, ctx.work, script)
        ctx.check(after.returncode == 0, f"importing every module and running the commands failed:\n{after.stderr[-2000:]}")
    finally:
        shutil.rmtree(scratch, ignore_errors=True)
    expected, got = json.loads(before.stdout), json.loads(after.stdout)
    want, have = expected["registry"], got["registry"]
    lost = sorted(set(want) - set(have))
    added = sorted(set(have) - set(want))
    ctx.check(not lost and not added, f"registered names changed: missing {lost}, new {added}")
    changed = [f"{name}: {have[name]} instead of {want[name]}" for name in sorted(want) if have[name] != want[name]]
    ctx.check(not changed, "commands now run other handlers:\n" + "\n".join(changed))
    for (argv, code, out, err), (_, code2, out2, err2) in zip(expected["runs"], got["runs"]):
        ctx.check((code, out) == (code2, out2), f"opsctl {' '.join(argv)} behaves differently:\n{out2}{err2}")

    ctx.write("tests/test_hidden_registry.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
