HIDDEN = '''
import unittest
from text_utils import slugify

CASES = [
    (("Hello, World!",), "hello-world"),
    (("Çok güzel bir gün",), "cok-guzel-bir-gun"),
    (("Straße & Ørsted",), "strasse-orsted"),
    (("ISTANBUL'da Işık Ilık",), "istanbul-da-isik-ilik"),
    (("Æther ŁÓDŹ",), "aether-lodz"),
    (("aaa bbb ccc", 6), "aaa"),
    (("aaa bbb ccc", 7), "aaa-bbb"),
    (("aaa bbb ccc", 3), "aaa"),
    (("abcdefghij", 4), "abcd"),
    (("ab cdefghij", 5), "ab"),
    (("  --Already--slugged--  ",), "already-slugged"),
    (("!!!",), "n-a"),
    (("",), "n-a"),
    (("日本語",), "n-a"),
    (("Version 2.0 — released",), "version-2-0-released"),
    (("x" * 60,), "x" * 50),
    (("one two three four five six seven eight nine ten eleven",), "one-two-three-four-five-six-seven-eight-nine-ten"),
]


class Hidden(unittest.TestCase):
    def test_cases(self):
        for args, expected in CASES:
            with self.subTest(args=args):
                self.assertEqual(slugify(*args), expected)
'''


def verify(ctx):
    ctx.write("tests/test_hidden.py", HIDDEN)
    ctx.passes([ctx.python, "-m", "unittest"])
