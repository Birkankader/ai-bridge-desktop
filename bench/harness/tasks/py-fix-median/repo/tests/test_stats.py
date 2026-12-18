import unittest

import stats


class StatsTest(unittest.TestCase):
    def test_mean(self):
        self.assertEqual(stats.mean([1, 2, 3, 4]), 2.5)

    def test_median_odd(self):
        self.assertEqual(stats.median([3, 1, 2]), 2)

    def test_median_even(self):
        self.assertEqual(stats.median([4, 1, 3, 2]), 2.5)

    def test_mode(self):
        self.assertEqual(stats.mode([1, 2, 2, 3, 3]), 2)

    def test_range(self):
        self.assertEqual(stats.value_range([5, -2, 9]), 11)


if __name__ == "__main__":
    unittest.main()
