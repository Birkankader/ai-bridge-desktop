import unittest

from pricing import rules


class RulesTest(unittest.TestCase):
    def test_bronze_and_silver(self):
        self.assertEqual(rules.loyalty_discount("bronze", 0), 0)
        self.assertEqual(rules.loyalty_discount("bronze", 6), 4)
        self.assertEqual(rules.loyalty_discount("silver", 3), 4)

    def test_new_gold_member(self):
        self.assertEqual(rules.loyalty_discount("gold", 1), 5)

    def test_unknown_tier(self):
        self.assertEqual(rules.loyalty_discount("platinum", 9), 0)

    def test_best_discount_is_a_maximum(self):
        self.assertGreaterEqual(rules.best_discount(5, 60000, "north", 40000, "bronze", 0), 1)


if __name__ == "__main__":
    unittest.main()
