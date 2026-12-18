import unittest

from tillbook import returns
from tillbook.errors import DataError

from tests.helpers import ledger_of, make_dataset, make_order, make_refund, make_store


class RefundTest(unittest.TestCase):
    def setUp(self):
        store = make_store()
        order = make_order("O-1", store.code, "2026-03-03T10:00:00Z", [("V003", 3, 250), ("B001", 2, 340)], paid=1430)
        self.refund = make_refund("R-1", "O-1", store.code, "2026-03-04T12:00:00Z", [(0, 1), (1, 2)], payout=930)
        self.ledger = ledger_of(make_dataset([store]), [order], [self.refund])

    def test_share_of_each_line(self):
        priced = self.ledger.priced_order("O-1")
        self.assertEqual(returns.line_refund(priced.lines[0], 1), 250)
        self.assertEqual(returns.line_refund(priced.lines[0], 2), 500)
        self.assertEqual(returns.refund_amount(priced, self.refund), 930)
        self.assertEqual(self.ledger.refund_amount(self.refund), 930)

    def test_cannot_return_more_than_sold(self):
        priced = self.ledger.priced_order("O-1")
        with self.assertRaises(DataError):
            returns.line_refund(priced.lines[1], 3)

    def test_refund_of_another_order(self):
        store = make_store()
        other = make_refund("R-2", "O-2", store.code, "2026-03-04T12:00:00Z", [(0, 1)], payout=250)
        with self.assertRaises(DataError):
            returns.refund_amount(self.ledger.priced_order("O-1"), other)

    def test_refunds_of_an_order(self):
        self.assertEqual([refund.refund_id for refund in self.ledger.repository.refunds_of("O-1")], ["R-1"])


if __name__ == "__main__":
    unittest.main()
