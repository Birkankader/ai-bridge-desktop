import io
import pathlib
import tempfile
import types
import unittest

from opsctl import cli, plugins, registry


def first(ctx, args):
    ctx.say("first")


def second(ctx, args):
    ctx.say("second")


class StandInRegistry:
    """Records what install() registers, instead of registering it."""

    def __init__(self):
        self.calls = []

    def register(self, handler, *, name=None):
        self.calls.append((name, handler))
        return handler


def plugin(name, commands):
    module = types.ModuleType(name)
    module.COMMANDS = commands
    return module


def run_with_config(text, *argv):
    with tempfile.TemporaryDirectory() as folder:
        path = pathlib.Path(folder) / "opsctl.ini"
        path.write_text(text, encoding="utf-8")
        out, err = io.StringIO(), io.StringIO()
        code = cli.main(["--config", str(path), *argv], out=out, err=err)
    return code, out.getvalue(), err.getvalue()


class PluginsTest(unittest.TestCase):
    def test_install_with_a_stand_in(self):
        stand_in = StandInRegistry()
        added = plugins.install(plugin("plugin_one", {"p-first": first, "p-second": second}), target=stand_in)
        self.assertEqual(added, ["p-first", "p-second"])
        self.assertEqual(stand_in.calls, [("p-first", first), ("p-second", second)])
        self.assertFalse(registry.is_registered("p-first"))

    def test_install_registers_once(self):
        saved = registry.snapshot()
        try:
            module = plugin("plugin_two", {"p-only": first})
            self.assertEqual(plugins.install(module), ["p-only"])
            self.assertIs(registry.lookup("p-only"), first)
            self.assertEqual(plugins.install(module), [])
        finally:
            registry.restore(saved)

    def test_plugins_from_the_configuration(self):
        code, out, _ = run_with_config("[plugins]\nmodules = opsctl.contrib.k8s\n", "k8s-pods")
        self.assertEqual(code, 0)
        self.assertIn("worker-55f1-1    CrashLoopBackOff", out)
        self.assertIn("opsctl.contrib.k8s", plugins.installed())

    def test_legacy_names(self):
        code, out, _ = run_with_config("[compat]\nlegacy_names = yes\n", "stat")
        self.assertEqual(code, 0)
        self.assertIn("environment: staging", out)
        self.assertIs(registry.lookup("st"), registry.lookup("status"))
        self.assertIs(registry.lookup("flush"), registry.lookup("cache-clear"))

    def test_environment_from_the_configuration(self):
        code, out, _ = run_with_config("[opsctl]\nenvironment = production\n", "status")
        self.assertEqual(out.splitlines()[0], "environment: production")


if __name__ == "__main__":
    unittest.main()
