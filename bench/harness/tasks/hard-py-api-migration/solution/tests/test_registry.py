import unittest

from opsctl import registry


def hello(ctx, args):
    return 0


def other(ctx, args):
    return 1


class RegistryTest(unittest.TestCase):
    def setUp(self):
        self.saved = registry.snapshot()

    def tearDown(self):
        registry.restore(self.saved)

    def test_register_returns_the_handler(self):
        self.assertIs(registry.register(hello, name="t-hello"), hello)
        self.assertIs(registry.lookup("t-hello"), hello)

    def test_duplicate_names_are_refused(self):
        registry.register(hello, name="t-dup")
        with self.assertRaises(registry.DuplicateCommand):
            registry.register(other, name="t-dup")
        self.assertIs(registry.lookup("t-dup"), hello)

    def test_invalid_names(self):
        for name in ("Upper", "9lives", "has space", "dot.ted", "-dash"):
            with self.subTest(name=name), self.assertRaises(ValueError):
                registry.register(hello, name=name)

    def test_handler_must_be_callable(self):
        with self.assertRaises(TypeError):
            registry.register(42, name="t-number")

    def test_alias(self):
        registry.register(hello, name="t-original")
        self.assertIs(registry.alias("t-copy", "t-original"), hello)
        self.assertIs(registry.lookup("t-copy"), hello)

    def test_register_many_keeps_order(self):
        registry.register_many([("t-b", hello), ("t-a", other)])
        self.assertEqual([name for name in registry.commands() if name.startswith("t-")], ["t-b", "t-a"])

    def test_unregister(self):
        registry.register(hello, name="t-gone")
        registry.unregister("t-gone")
        self.assertFalse(registry.is_registered("t-gone"))
        with self.assertRaises(registry.UnknownCommand):
            registry.unregister("t-gone")

    def test_unknown_command(self):
        with self.assertRaises(registry.UnknownCommand):
            registry.lookup("t-nothing")
        with self.assertRaises(LookupError):
            registry.lookup("t-nothing")


if __name__ == "__main__":
    unittest.main()
