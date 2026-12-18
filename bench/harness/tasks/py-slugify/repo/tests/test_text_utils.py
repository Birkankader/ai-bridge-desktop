import unittest

from text_utils import collapse_spaces, slugify, title_case


class TextUtilsTest(unittest.TestCase):
    def test_collapse_spaces(self):
        self.assertEqual(collapse_spaces("  a \t b\n c "), "a b c")

    def test_title_case(self):
        self.assertEqual(title_case("hELLO wORLD"), "Hello World")

    def test_slugify_basic(self):
        self.assertEqual(slugify("Hello, World!"), "hello-world")


if __name__ == "__main__":
    unittest.main()
