HIDDEN = '''
import unittest
import stats

class Hidden(unittest.TestCase):
    def test_even(self):
        self.assertEqual(stats.median([1, 2, 3, 4]), 2.5)
        self.assertEqual(stats.median([10, 2]), 6)
        self.assertEqual(stats.median([-1, -3, 5, 7, 0, 2]), 1)

    def test_odd(self):
        self.assertEqual(stats.median([5]), 5)
        self.assertEqual(stats.median([9, 1, 5]), 5)

    def test_empty(self):
        with self.assertRaises(ValueError):
            stats.median([])

    def test_others_unchanged(self):
        self.assertEqual(stats.mean([2, 4]), 3)
        self.assertEqual(stats.mode([4, 4, 1, 1]), 1)
        self.assertEqual(stats.value_range([3, 3]), 0)
        with self.assertRaises(ValueError):
            stats.mode([])
'''


def verify(ctx):
    ctx.check(ctx.tests_kept("tests/test_stats.py"), "existing tests were changed or removed")
    ctx.write("tests/test_hidden.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
