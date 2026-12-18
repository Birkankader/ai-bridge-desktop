import unittest
from datetime import date

from tillbook.reporting import export, tables
from tillbook.reporting.daily import daily_report
from tillbook.reporting.period import period_report

from tests.helpers import ledger_of, make_dataset, make_order, make_refund, make_store


def small_ledger():
    store = make_store()
    code = store.code
    orders = [
        make_order("A", code, "2026-03-03T10:00:00+00:00", [("B001", 2, 340)], paid=680),
        make_order("B", code, "2026-03-04T09:12:00+00:00", [("H002", 1, 490), ("N001", 1, 210)], member="gold", paid=630),
        make_order("C", code, "2026-03-04T17:45:00+00:00", [("V003", 3, 250)], paid=750, method="cash"),
        make_order("D", code, "2026-03-04T18:00:00+00:00", [("S001", 1, 320)], status="voided"),
        make_order("E", code, "2026-03-05T08:00:00+00:00", [("S001", 1, 320)], paid=320),
    ]
    refunds = [make_refund("R1", "A", code, "2026-03-04T12:00:00+00:00", [(0, 1)], payout=340)]
    return ledger_of(make_dataset([store]), orders, refunds)


class DailyReportTest(unittest.TestCase):
    def setUp(self):
        self.ledger = small_ledger()
        self.report = daily_report(self.ledger, "RKV-09", date(2026, 3, 4))

    def test_figures(self):
        report = self.report
        self.assertEqual((report.orders, report.items), (2, 5))
        self.assertEqual((report.gross, report.discounts, report.tax, report.sales), (1450, 70, 230, 1380))
        self.assertEqual((report.refund_count, report.refunds, report.net_sales), (1, 340, 1040))
        self.assertEqual((report.collected, report.over_short), (1040, 0))
        self.assertEqual(report.average_order, 690)

    def test_breakdowns(self):
        self.assertEqual(self.report.by_hour, {9: (1, 630), 17: (1, 750)})
        self.assertEqual(self.report.by_category, {"beverages": (3, 750), "household": (1, 441), "newspapers": (1, 189)})

    def test_a_day_without_orders(self):
        report = daily_report(self.ledger, "RKV-09", date(2026, 3, 9))
        self.assertEqual((report.orders, report.sales, report.over_short, report.average_order), (0, 0, 0, 0))

    def test_text(self):
        text = tables.render_daily(self.report, hours=True, by_category=True)
        self.assertIn("Day       2026-03-04 (Atlantic/Reykjavik, UTC+00:00)", text)
        self.assertIn("Tax (included)               230", text)
        self.assertIn("Over/short                     0", text)
        self.assertIn("09:00-10:00", text)

    def test_period(self):
        period = period_report(self.ledger, "RKV-09", date(2026, 3, 3), date(2026, 3, 5))
        self.assertEqual([day.orders for day in period.days], [1, 2, 1])
        self.assertEqual((period.sales, period.refunds, period.net_sales, period.over_short), (2380, 340, 2040, 0))
        self.assertEqual(period.best_day().day, date(2026, 3, 4))
        self.assertEqual(period.days_over_short(), [])

    def test_csv(self):
        text = export.daily_csv([self.report])
        header, row = text.splitlines()
        self.assertTrue(header.startswith("store,day,currency,orders"))
        self.assertTrue(row.startswith("RKV-09,2026-03-04,ISK,2,5,1450,70,230,1380,1,340,1040,1040,0"))


if __name__ == "__main__":
    unittest.main()
