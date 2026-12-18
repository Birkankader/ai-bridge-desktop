import unittest

from shopdesk.repository import CustomerRepository, OrderRepository
from tests.support import fresh_db


class CustomerRepositoryTest(unittest.TestCase):
    def setUp(self):
        self.conn = fresh_db(self)
        self.customers = CustomerRepository(self.conn)

    def test_create_and_get(self):
        created = self.customers.create("Anna Schmidt", " Anna@Example.COM ", "Berlin", "2026-01-05T09:00:00+00:00")
        again = self.customers.get(created.id)
        self.assertEqual(again, created)
        self.assertEqual(again.display_name, "Anna Schmidt")
        self.assertEqual(again.email, "anna@example.com")
        self.assertEqual(again.city, "Berlin")
        self.assertEqual(again.created_at, "2026-01-05T09:00:00+00:00")
        self.assertIsNone(self.customers.get(created.id + 1))

    def test_display_names(self):
        cases = {
            "  Jean   Paul Sartre ": "Jean Paul Sartre",
            "Schmidt, Anna": "Anna Schmidt",
            "Madonna": "Madonna",
            "": "",
        }
        for name, shown in cases.items():
            with self.subTest(name=name):
                self.assertEqual(self.customers.create(name).display_name, shown)

    def test_by_email(self):
        created = self.customers.create("Lena Vogel", "lena@example.com")
        self.assertEqual(self.customers.by_email("LENA@example.com "), created)
        self.assertIsNone(self.customers.by_email("nobody@example.com"))

    def test_rename(self):
        created = self.customers.create("Lena Vogel")
        self.customers.rename(created.id, "Vogel-Braun, Lena")
        self.assertEqual(self.customers.get(created.id).display_name, "Lena Vogel-Braun")
        with self.assertRaises(KeyError):
            self.customers.rename(9999, "Nobody")

    def test_search(self):
        anna = self.customers.create("Anna Schmidt")
        old = self.customers.create("Schmidt, Anna Maria")
        jan = self.customers.create("Jan Schmidtke")
        self.customers.create("Lena Vogel")
        self.assertEqual([c.id for c in self.customers.search("SCHMIDT")], [old.id, anna.id, jan.id])
        self.assertEqual([c.id for c in self.customers.search("  anna   maria ")], [old.id])
        self.assertEqual([c.id for c in self.customers.search("maria schmidt")], [old.id])
        self.assertEqual(self.customers.search("zz"), [])

    def test_delete_takes_the_orders_along(self):
        customer = self.customers.create("Lena Vogel")
        OrderRepository(self.conn).create(customer.id, 1500, "2026-02-01")
        self.customers.delete(customer.id)
        self.assertIsNone(self.customers.get(customer.id))
        self.assertEqual(self.conn.execute("SELECT COUNT(*) FROM orders").fetchone()[0], 0)


class OrderRepositoryTest(unittest.TestCase):
    def setUp(self):
        self.conn = fresh_db(self)
        self.customer = CustomerRepository(self.conn).create("Lena Vogel")
        self.orders = OrderRepository(self.conn)

    def test_for_customer_by_date(self):
        late = self.orders.create(self.customer.id, 900, "2026-03-02")
        early = self.orders.create(self.customer.id, 1200, "2026-01-15", status="paid")
        self.assertEqual([o.id for o in self.orders.for_customer(self.customer.id)], [early.id, late.id])

    def test_status(self):
        order = self.orders.create(self.customer.id, 900, "2026-03-02")
        self.orders.set_status(order.id, "cancelled")
        self.assertEqual(self.orders.get(order.id).status, "cancelled")
        with self.assertRaises(ValueError):
            self.orders.set_status(order.id, "lost")

    def test_unknown_customer(self):
        with self.assertRaises(Exception):
            self.orders.create(9999, 100, "2026-03-02")


if __name__ == "__main__":
    unittest.main()
