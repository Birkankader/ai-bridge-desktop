"""Reading and writing customers and orders."""

import datetime

from . import names
from .models import ORDER_STATUSES, Customer, Order

CUSTOMER_COLUMNS = "id, given_name, family_name, email, city, created_at"
ORDER_COLUMNS = "id, customer_id, total_cents, placed_at, status"


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def _clean_email(email):
    email = (email or "").strip().lower()
    return email or None


class CustomerRepository:
    def __init__(self, conn):
        self.conn = conn

    def create(self, name, email=None, city=None, created_at=None):
        given, family = names.split_name(name)
        cursor = self.conn.execute(
            "INSERT INTO customers (given_name, family_name, email, city, created_at) VALUES (?, ?, ?, ?, ?)",
            (given, family, _clean_email(email), city, created_at or _now()),
        )
        self.conn.commit()
        return self.get(cursor.lastrowid)

    def get(self, customer_id):
        row = self.conn.execute(f"SELECT {CUSTOMER_COLUMNS} FROM customers WHERE id = ?", (customer_id,)).fetchone()
        return Customer.from_row(row) if row else None

    def by_email(self, email):
        row = self.conn.execute(
            f"SELECT {CUSTOMER_COLUMNS} FROM customers WHERE email = ?", (_clean_email(email),)
        ).fetchone()
        return Customer.from_row(row) if row else None

    def all(self):
        rows = self.conn.execute(f"SELECT {CUSTOMER_COLUMNS} FROM customers ORDER BY id")
        return [Customer.from_row(row) for row in rows]

    def rename(self, customer_id, name):
        given, family = names.split_name(name)
        cursor = self.conn.execute(
            "UPDATE customers SET given_name = ?, family_name = ? WHERE id = ?", (given, family, customer_id)
        )
        self.conn.commit()
        if cursor.rowcount == 0:
            raise KeyError(customer_id)

    def search(self, text):
        """Customers whose display name contains `text`, ignoring case; see the README."""
        needle = names.normalize(text).casefold()
        found = [customer for customer in self.all() if needle in customer.display_name.casefold()]
        return sorted(found, key=lambda customer: (customer.display_name.casefold(), customer.id))

    def delete(self, customer_id):
        self.conn.execute("DELETE FROM customers WHERE id = ?", (customer_id,))
        self.conn.commit()


class OrderRepository:
    def __init__(self, conn):
        self.conn = conn

    def create(self, customer_id, total_cents, placed_at, status="open"):
        if status not in ORDER_STATUSES:
            raise ValueError(f"unknown status {status!r}")
        cursor = self.conn.execute(
            "INSERT INTO orders (customer_id, total_cents, placed_at, status) VALUES (?, ?, ?, ?)",
            (customer_id, total_cents, placed_at, status),
        )
        self.conn.commit()
        return self.get(cursor.lastrowid)

    def get(self, order_id):
        row = self.conn.execute(f"SELECT {ORDER_COLUMNS} FROM orders WHERE id = ?", (order_id,)).fetchone()
        return Order.from_row(row) if row else None

    def for_customer(self, customer_id):
        rows = self.conn.execute(
            f"SELECT {ORDER_COLUMNS} FROM orders WHERE customer_id = ? ORDER BY placed_at, id", (customer_id,)
        )
        return [Order.from_row(row) for row in rows]

    def set_status(self, order_id, status):
        if status not in ORDER_STATUSES:
            raise ValueError(f"unknown status {status!r}")
        cursor = self.conn.execute("UPDATE orders SET status = ? WHERE id = ?", (status, order_id))
        self.conn.commit()
        if cursor.rowcount == 0:
            raise KeyError(order_id)
