import unittest
from datetime import date

from tillbook.promotions import Promotion
from tillbook.tax import line_tax

from tests.helpers import ledger_of, make_dataset, make_order, make_store

PHOENIX = dict(code="PHX-09", zone="America/Phoenix", currency="USD", region="US-AZ-PHX", included=False)
TOKYO = dict(code="TYO-09", zone="Asia/Tokyo", currency="JPY", region="JP", included=True)


def promotion(code, store, kind, first="2026-03-01", last="2026-03-31", **fields):
    return Promotion(code=code, store=store, kind=kind, first_day=date.fromisoformat(first),
                     last_day=date.fromisoformat(last), **fields)


class TaxTest(unittest.TestCase):
    def test_added_at_the_till(self):
        self.assertEqual(line_tax(350, "8.6", included=False), 30)
        self.assertEqual(line_tax(1000, "2", included=False), 20)

    def test_included_in_the_price(self):
        self.assertEqual(line_tax(490, "24", included=True), 95)
        self.assertEqual(line_tax(1080, "8", included=True), 80)

    def test_exempt(self):
        self.assertEqual(line_tax(210, "0", included=True), 0)


class PricingTest(unittest.TestCase):
    def price(self, store, lines, member=None, promotions=(), at="2026-03-04T12:00:00Z"):
        ledger = ledger_of(make_dataset([store], promotions), [make_order("O-1", store.code, at, lines, member)])
        return ledger.priced_order("O-1")

    def test_tax_added_at_the_till(self):
        priced = self.price(make_store(**PHOENIX), [("V003", 2, 175)])
        line = priced.lines[0]
        self.assertEqual((line.gross, line.net, line.tax, line.total), (350, 350, 30, 380))

    def test_tax_included(self):
        priced = self.price(make_store(), [("H002", 1, 490), ("N001", 1, 210)])
        self.assertEqual([line.tax for line in priced.lines], [95, 0])
        self.assertEqual(priced.total, 700)

    def test_member_discount(self):
        priced = self.price(make_store(), [("H002", 1, 490), ("N001", 1, 210)], member="gold")
        self.assertEqual([line.member_discount for line in priced.lines], [49, 21])
        self.assertEqual(priced.tax, 85)
        self.assertEqual(priced.total, 630)

    def test_promotion_beats_member_discount(self):
        store = make_store()
        sale = promotion("BAKERY20", store.code, "percent", value="20", categories=frozenset({"bakery"}))
        priced = self.price(store, [("B001", 2, 340)], member="staff", promotions=[sale])
        line = priced.lines[0]
        self.assertEqual((line.promotion, line.promotion_discount, line.member_discount), ("BAKERY20", 136, 0))

    def test_largest_promotion_wins_and_first_listed_on_a_tie(self):
        store = make_store()
        promotions = [
            promotion("CROISSANT30", store.code, "amount", value=30, skus=frozenset({"B001"})),
            promotion("BAKERY10", store.code, "percent", value="10", categories=frozenset({"bakery"})),
        ]
        self.assertEqual(self.price(store, [("B001", 1, 300)], promotions=promotions).lines[0].promotion, "CROISSANT30")
        self.assertEqual(self.price(store, [("B001", 1, 400)], promotions=promotions).lines[0].promotion, "BAKERY10")

    def test_multibuy(self):
        store = make_store()
        deal = promotion("CHIPS3FOR2", store.code, "multibuy", buy=3, pay=2, skus=frozenset({"S001"}))
        line = self.price(store, [("S001", 7, 230)], promotions=[deal]).lines[0]
        self.assertEqual((line.promotion, line.promotion_discount), ("CHIPS3FOR2", 460))

    def test_multibuy_without_enough_units_leaves_the_member_discount(self):
        store = make_store()
        deal = promotion("CHIPS3FOR2", store.code, "multibuy", buy=3, pay=2, skus=frozenset({"S001"}))
        line = self.price(store, [("S001", 2, 230)], member="silver", promotions=[deal]).lines[0]
        self.assertEqual((line.promotion, line.member_discount, line.total), (None, 23, 437))

    def test_promotions_run_on_the_stores_business_days(self):
        store = make_store(**TOKYO)
        deal = promotion("ONIGIRI30", store.code, "amount", first="2026-03-04", last="2026-03-07",
                         value=30, skus=frozenset({"B001"}))
        line = self.price(store, [("B001", 1, 180)], promotions=[deal], at="2026-03-04T00:30:00+09:00").lines[0]
        self.assertEqual(line.promotion, "ONIGIRI30")
        line = self.price(store, [("B001", 1, 180)], promotions=[deal], at="2026-03-03T23:30:00+09:00").lines[0]
        self.assertIsNone(line.promotion)


if __name__ == "__main__":
    unittest.main()
