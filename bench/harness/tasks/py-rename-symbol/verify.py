import re

HIDDEN = '''
import unittest

from shop import cli, invoices, orders, users


class Hidden(unittest.TestCase):
    def test_renamed(self):
        self.assertFalse(hasattr(users, "get_user_name"))
        self.assertEqual(users.fetch_user_name(3), "Grace")
        self.assertEqual(users.fetch_user_name(0), "unknown")

    def test_others_kept(self):
        self.assertEqual(users.get_user_names([1, 9]), ["Ada", "unknown"])
        self.assertEqual(users.get_user_name_length(1), 3)

    def test_callers(self):
        self.assertEqual(orders.order_summary({"user_id": 2, "items": []}), "Linus bought 0 item(s)")
        self.assertEqual(invoices.invoice_header({"user_id": 3, "number": 1}), "Invoice #1 for Grace")
        self.assertEqual(invoices.batch_headers([{"user_id": 1, "number": 2}]), ["#2: Ada"])
        self.assertEqual(cli.main(["1"]), 0)
'''


def verify(ctx):
    for rel in ctx.files():
        if rel.endswith((".py", ".md")):
            text = ctx.read(rel)
            ctx.check(not re.search(r"\bget_user_name\b", text), f"{rel} still mentions get_user_name")
    ctx.check("fetch_user_name" in ctx.read("docs/users.md"), "docs/users.md does not name fetch_user_name")
    ctx.check("get_user_names(" in ctx.read("docs/users.md"), "docs/users.md lost get_user_names")
    ctx.check("get_user_name_length(" in ctx.read("docs/users.md"), "docs/users.md lost get_user_name_length")
    ctx.check(re.search(r"^def fetch_user_name\(user_id\):", ctx.read("shop/users.py"), re.M), "fetch_user_name is not defined in shop/users.py")
    ctx.write("tests/test_hidden.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
