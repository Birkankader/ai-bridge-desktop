HIDDEN = '''
import unittest

from inventory.pricing import line_total, order_total
from inventory.stock import OutOfStock, Stock


class Hidden(unittest.TestCase):
    def test_remove_exact_and_over(self):
        stock = Stock()
        stock.add("X", 4)
        stock.remove("X", 4)
        self.assertEqual(stock.level("X"), 0)
        with self.assertRaises(OutOfStock):
            stock.remove("X", 1)
        self.assertEqual(stock.level("X"), 0)
        with self.assertRaises(OutOfStock):
            stock.remove("missing", 1)

    def test_low_threshold(self):
        stock = Stock()
        for sku, n in (("d", 3), ("a", 2), ("c", 7)):
            stock.add(sku, n)
        self.assertEqual(stock.low(3), ["a"])
        self.assertEqual(stock.low(8), ["a", "c", "d"])

    def test_pricing(self):
        self.assertEqual(line_total(199, 10), 1891)
        self.assertEqual(line_total(10, 11), 105)
        self.assertEqual(line_total(10, 1), 10)
        self.assertEqual(order_total([], 0), 0)
        self.assertEqual(order_total([(1000, 10)], 100), 9400)
        self.assertEqual(order_total([(1, 1)], 2), 0)

    def test_add_validation(self):
        with self.assertRaises(ValueError):
            Stock().add("a", 0)
'''


def verify(ctx):
    ctx.check(ctx.tests_kept("tests/test_stock.py", "tests/test_pricing.py"), "existing tests were changed or removed")
    ctx.write("tests/test_hidden.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
