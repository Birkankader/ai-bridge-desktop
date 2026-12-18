import datetime
import unittest

from ledgerly.numbering import InvoiceNumberer, parse


class NumberingTest(unittest.TestCase):
    def test_sequence_per_year(self):
        numberer = InvoiceNumberer()
        self.assertEqual(numberer.next(datetime.date(2026, 1, 2)), "INV-2026-0001")
        self.assertEqual(numberer.next(datetime.date(2026, 3, 9)), "INV-2026-0002")
        self.assertEqual(numberer.next(datetime.date(2027, 1, 4)), "INV-2027-0001")

    def test_numberers_are_independent(self):
        first, second = InvoiceNumberer(), InvoiceNumberer("CRN")
        first.next(datetime.date(2026, 1, 2))
        self.assertEqual(second.next(datetime.date(2026, 1, 2)), "CRN-2026-0001")

    def test_seen_numbers_are_skipped(self):
        numberer = InvoiceNumberer()
        numberer.seen("INV-2026-0041")
        numberer.seen("CRN-2026-0900")
        self.assertEqual(numberer.next(datetime.date(2026, 6, 1)), "INV-2026-0042")

    def test_parse(self):
        self.assertEqual(parse("INV-2026-0042"), {"prefix": "INV", "year": 2026, "sequence": 42})
        with self.assertRaises(ValueError):
            parse("INV-26-1")

    def test_prefix_is_checked(self):
        with self.assertRaises(ValueError):
            InvoiceNumberer("inv")


if __name__ == "__main__":
    unittest.main()
