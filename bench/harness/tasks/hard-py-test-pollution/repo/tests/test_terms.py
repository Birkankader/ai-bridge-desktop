import datetime
import unittest
from decimal import Decimal

from ledgerly.money import Money
from ledgerly.terms import NET_14, TWO_TEN_NET_30, PaymentTerms

ISSUED = datetime.date(2026, 3, 25)


class TermsTest(unittest.TestCase):
    def test_due_date(self):
        self.assertEqual(NET_14.due_date(ISSUED), datetime.date(2026, 4, 8))
        self.assertEqual(TWO_TEN_NET_30.due_date(ISSUED), datetime.date(2026, 4, 24))

    def test_early_payment(self):
        total = Money.of("1000", "EUR")
        self.assertEqual(TWO_TEN_NET_30.amount_due(total, ISSUED, datetime.date(2026, 4, 4)), Money.of("980", "EUR"))
        self.assertEqual(TWO_TEN_NET_30.amount_due(total, ISSUED, datetime.date(2026, 4, 5)), Money.of("1000", "EUR"))
        self.assertEqual(NET_14.amount_due(total, ISSUED, ISSUED), total)

    def test_describe(self):
        self.assertEqual(NET_14.describe(), "Net 14 days")
        self.assertEqual(TWO_TEN_NET_30.describe(), "2% within 10 days, net 30 days")
        self.assertEqual(PaymentTerms(days=60, early_days=14, early_discount=Decimal("0.015")).describe(),
                         "1.5% within 14 days, net 60 days")


if __name__ == "__main__":
    unittest.main()
