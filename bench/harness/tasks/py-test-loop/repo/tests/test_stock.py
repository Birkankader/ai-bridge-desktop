import unittest

from inventory.stock import OutOfStock, Stock


class StockTest(unittest.TestCase):
    def test_add_and_remove(self):
        stock = Stock()
        stock.add("A", 5)
        stock.remove("A", 2)
        self.assertEqual(stock.level("A"), 3)

    def test_remove_too_many(self):
        stock = Stock()
        stock.add("A", 2)
        with self.assertRaises(OutOfStock):
            stock.remove("A", 3)
        self.assertEqual(stock.level("A"), 2)

    def test_low(self):
        stock = Stock()
        stock.add("B", 5)
        stock.add("A", 1)
        stock.add("C", 9)
        self.assertEqual(stock.low(5), ["A"])


if __name__ == "__main__":
    unittest.main()
