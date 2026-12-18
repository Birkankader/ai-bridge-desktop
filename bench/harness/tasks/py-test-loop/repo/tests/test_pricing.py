import unittest

from inventory.pricing import line_total, order_total


class PricingTest(unittest.TestCase):
    def test_line_total_bulk(self):
        self.assertEqual(line_total(100, 9), 900)
        self.assertEqual(line_total(100, 10), 950)

    def test_order_total(self):
        self.assertEqual(order_total([(100, 2), (50, 1)]), 250)
        self.assertEqual(order_total([(100, 2)], coupon_cents=50), 150)
        self.assertEqual(order_total([(100, 1)], coupon_cents=500), 0)


if __name__ == "__main__":
    unittest.main()
