import unittest

from tidewater.__main__ import height


class HeightTest(unittest.TestCase):
    def test_zero(self):
        self.assertAlmostEqual(height([(1.0, 0.0, 0.0)], 5), 1.0)
