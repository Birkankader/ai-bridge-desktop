import datetime
import unittest

from shopdesk import reports
from shopdesk.repository import CustomerRepository, OrderRepository
from tests.support import fresh_db


class ReportsTest(unittest.TestCase):
    def setUp(self):
        self.conn = fresh_db(self)
        customers = CustomerRepository(self.conn)
        self.orders = OrderRepository(self.conn)
        self.anna = customers.create("Anna Schmidt", city="Berlin")
        self.lena = customers.create("Vogel, Lena", city="Hamburg")
        self.cher = customers.create("Cher", city="Berlin")
        self.anon = customers.create("Abel Zander")
        self.anna2 = customers.create("anna schmidt", city="Bremen")

    def test_top_customers(self):
        self.orders.create(self.anna.id, 5000, "2026-01-10")
        self.orders.create(self.anna.id, 2500, "2026-02-10", status="paid")
        self.orders.create(self.lena.id, 9000, "2026-01-12", status="cancelled")
        self.orders.create(self.lena.id, 7500, "2026-02-01")
        self.orders.create(self.cher.id, 7500, "2026-02-03")
        self.assertEqual(reports.top_customers(self.conn), [
            {"id": self.anna.id, "name": "Anna Schmidt", "orders": 2, "total_cents": 7500},
            {"id": self.lena.id, "name": "Lena Vogel", "orders": 1, "total_cents": 7500},
            {"id": self.cher.id, "name": "Cher", "orders": 1, "total_cents": 7500},
        ])
        self.assertEqual(len(reports.top_customers(self.conn, limit=1)), 1)

    def test_customers_by_city(self):
        self.assertEqual(reports.customers_by_city(self.conn), {
            "Berlin": ["Anna Schmidt", "Cher"],
            "Bremen": ["anna schmidt"],
            "Hamburg": ["Lena Vogel"],
        })

    def test_overdue_orders(self):
        old = self.orders.create(self.lena.id, 4200, "2026-01-02")
        self.orders.create(self.anna.id, 1000, "2026-01-02", status="paid")
        self.orders.create(self.cher.id, 3000, "2026-02-20")
        self.assertEqual(reports.overdue_orders(self.conn, datetime.date(2026, 3, 1)), [
            {"order": old.id, "customer": "Lena Vogel", "placed_at": "2026-01-02", "total_cents": 4200},
        ])

    def test_duplicate_names(self):
        self.assertEqual(reports.duplicate_names(self.conn), [("Anna Schmidt", [self.anna.id, self.anna2.id])])


if __name__ == "__main__":
    unittest.main()
