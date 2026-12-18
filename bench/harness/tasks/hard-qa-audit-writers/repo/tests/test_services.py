import unittest

from harbor.audit.queries import history
from harbor.audit.writer import AuditWriter
from harbor.inventory.adjustments import apply_adjustment
from harbor.inventory.pallets import PalletService
from harbor.orders.cancellation import cancel_order
from harbor.storage.stores import AuditLogStore, OrderStore
from tests.support import memory_db


class ServicesTest(unittest.TestCase):
    def setUp(self):
        self.db = memory_db(self)
        self.audit = AuditWriter(self.db.conn)

    def test_pallet_changes_are_recorded(self):
        pallets = PalletService(self.db, self.audit)
        pallet = pallets.create("olga", "A-01-1", "SKU-1", 40, "L7", "2027-01-01")
        self.assertTrue(pallets.set_quantity("olga", pallet, 38))
        self.assertFalse(pallets.set_quantity("olga", pallet, 38))
        actions = [row["action"] for row in pallets.history(pallet)]
        self.assertEqual(actions, ["pallet.created", "pallet.quantity_changed"])

    def test_adjustment(self):
        self.assertEqual(apply_adjustment(self.db.conn, "SKU-1", "A-01-1", 5, "olga", "found"), 5)
        self.assertEqual(apply_adjustment(self.db.conn, "SKU-1", "A-01-1", -2, "olga", "damage"), 3)
        with self.assertRaises(ValueError):
            apply_adjustment(self.db.conn, "SKU-1", "A-01-1", -9, "olga", "count")
        self.assertEqual(len(history(self.db, "sku:SKU-1")), 2)

    def test_cancel_order(self):
        cursor = self.db.conn.execute(
            "INSERT INTO orders (number, status, total_cents, placed_at) VALUES ('X-1', 'open', 100, '2026-05-01')")
        order_id = cursor.lastrowid
        self.assertTrue(cancel_order(self.db.conn, order_id, "olga", "customer called"))
        self.assertFalse(cancel_order(self.db.conn, order_id, "olga", "again"))
        self.assertEqual([row["action"] for row in history(self.db, f"order:{order_id}")], ["order.cancelled"])
        self.assertEqual(OrderStore(self.db.conn).purge_before("2030-01-01"), 1)

    def test_audit_store(self):
        self.audit.record("olga", "x.made", "x:1")
        store = AuditLogStore(self.db.conn)
        self.assertEqual(store.count(), 1)
        self.assertEqual(store.purge_before("2000-01-01"), 0)
        self.assertEqual(len(store.entries_for("x:1")), 1)


if __name__ == "__main__":
    unittest.main()
