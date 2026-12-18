import ast

HIDDEN = '''
import unittest
from unittest import mock

import accounts
import contacts
import newsletter
import validation

VALID = ["a@b.io", "first.last+tag@sub.example.com", "x_y%z@host-1.org", "UP@CASE.COM"]
INVALID = ["", "plain", "a@b", "a@b.c", "a@@b.io", "a b@c.io", "@b.io", "a@.io", "a@b.io ", "a@b_c.io"]


class Hidden(unittest.TestCase):
    def test_helper(self):
        for address in VALID:
            self.assertIs(validation.is_valid_email(address), True, address)
        for address in INVALID:
            self.assertIs(validation.is_valid_email(address), False, address)

    def test_modules_use_helper(self):
        calls = []

        def spy(address):
            calls.append(address)
            return True

        original = validation.is_valid_email
        targets = [mock.patch.object(validation, "is_valid_email", spy)]
        for module in (accounts, newsletter, contacts):
            for name in dir(module):
                if getattr(module, name) is original:
                    targets.append(mock.patch.object(module, name, spy))
        for patch in targets:
            patch.start()
        try:
            accounts.create_account("not valid", "longenough")
            self.assertEqual(newsletter.subscribe(["also not"]), (["also not"], []))
            self.assertTrue(contacts.contact_card("n", "nope")["reachable"])
        finally:
            for patch in targets:
                patch.stop()
        self.assertEqual(calls.count("not valid"), 1)
        self.assertIn("also not", calls)
        self.assertIn("nope", calls)

    def test_behaviour(self):
        self.assertEqual(newsletter.subscribe([" a@b.io ", "bad", "A@b.IO"]), (["a@b.io"], ["bad"]))
        with self.assertRaises(accounts.SignupError):
            accounts.create_account("ok@example.com", "short")
        self.assertEqual(contacts.contact_card("Q", " q@example.net ")["email"], "q@example.net")
'''


def verify(ctx):
    ctx.check(ctx.exists("validation.py"), "validation.py was not created")
    tree = ast.parse(ctx.read("validation.py"))
    names = {node.name for node in tree.body if isinstance(node, ast.FunctionDef)}
    ctx.check("is_valid_email" in names, "validation.py has no is_valid_email function")
    for module in ("accounts.py", "newsletter.py", "contacts.py"):
        ctx.check("A-Za-z0-9._%+-" not in ctx.read(module), f"{module} still has its own email pattern")
    ctx.check(ctx.tests_kept("tests/test_email_users.py"), "existing tests were changed or removed")
    ctx.write("tests/test_hidden.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
