import unittest

from shop import cli, invoices, orders
from shop.users import get_user_name, get_user_name_length, get_user_names


class UsersTest(unittest.TestCase):
    def test_get_user_name(self):
        self.assertEqual(get_user_name(1), "Ada")
        self.assertEqual(get_user_name(99), "unknown")

    def test_names(self):
        self.assertEqual(get_user_names([3, 2]), ["Grace", "Linus"])
        self.assertEqual(get_user_name_length(2), 5)

    def test_callers(self):
        self.assertEqual(orders.order_summary({"user_id": 3, "items": [1, 2]}), "Grace bought 2 item(s)")
        self.assertEqual(invoices.invoice_header({"user_id": 1, "number": 7}), "Invoice #7 for Ada")
        self.assertEqual(cli.main(["2"]), 0)


if __name__ == "__main__":
    unittest.main()
