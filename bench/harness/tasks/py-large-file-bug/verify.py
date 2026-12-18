import ast

HIDDEN = '''
import unittest

from pricing import rules


class Hidden(unittest.TestCase):
    def test_loyalty_table(self):
        expected = {
            ("gold", 0): 5, ("gold", 1): 5, ("gold", 2): 10, ("gold", 4): 10, ("gold", 5): 15, ("gold", 7): 15, ("gold", 30): 15,
            ("silver", 0): 2, ("silver", 2): 4, ("silver", 5): 8, ("silver", 9): 8,
            ("bronze", 1): 0, ("bronze", 2): 2, ("bronze", 5): 4,
            ("platinum", 7): 0,
        }
        for (tier, years), percent in expected.items():
            with self.subTest(tier=tier, years=years):
                self.assertEqual(rules.loyalty_discount(tier, years), percent)

    def test_negative_years(self):
        with self.assertRaises(ValueError):
            rules.loyalty_discount("gold", -1)

    def test_best_discount(self):
        self.assertEqual(rules.best_discount(1, 0, "nowhere", 0, "gold", 7), 15)
'''

ALLOWED = {"loyalty_band", "loyalty_discount", "LOYALTY_PERCENT"}


def top_level(source):
    out = {}
    for node in ast.parse(source).body:
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
            out[node.name] = ast.dump(node)
        elif isinstance(node, ast.Assign):
            for target in node.targets:
                if isinstance(target, ast.Name):
                    out[target.id] = ast.dump(node)
    return out


def verify(ctx):
    before = top_level(ctx.fixture_text("pricing/rules.py"))
    after = top_level(ctx.read("pricing/rules.py"))
    for name, dump in before.items():
        if name not in ALLOWED:
            ctx.check(after.get(name) == dump, f"{name} was changed or removed")
    ctx.check(ctx.tests_kept("tests/test_rules.py"), "existing tests were changed or removed")
    ctx.write("tests/test_hidden.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
