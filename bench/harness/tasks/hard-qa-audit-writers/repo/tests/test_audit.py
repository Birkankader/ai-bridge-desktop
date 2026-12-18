import json
import unittest

from harbor.audit.importers import CsvAuditImporter, JsonAuditImporter
from harbor.audit.queries import count_by_actor, history, legacy_writes
from harbor.audit.writer import AuditWriter
from tests.support import memory_db, seed_entries


def fixed_clock():
    return "2026-05-04T10:00:00+00:00"


class AuditWriterTest(unittest.TestCase):
    def setUp(self):
        self.db = memory_db(self)
        self.writer = AuditWriter(self.db.conn, clock=fixed_clock)

    def test_record(self):
        entry_id = self.writer.record(7, "order.cancelled", "order:42", {"reason": "duplicate"})
        rows = history(self.db, "order:42")
        self.assertEqual([row["id"] for row in rows], [entry_id])
        self.assertEqual(rows[0]["actor"], "7")
        self.assertEqual(json.loads(rows[0]["details"]), {"reason": "duplicate"})

    def test_record_many(self):
        count = self.writer.record_many([("a", "x.made", "x:1", None), ("b", "x.made", "x:2", {"n": 1})])
        self.assertEqual(count, 2)
        self.assertEqual(count_by_actor(self.db, "2026-01-01"), {"a": 1, "b": 1})

    def test_prune(self):
        seed_entries(self.db.conn, [("a", "old", "x:1", "2001-01-01T00:00:00+00:00")])
        self.writer.record("a", "new", "x:1")
        self.assertEqual(self.writer.prune(), 1)
        self.assertEqual([row["action"] for row in history(self.db, "x:1")], ["new"])


class ImporterTest(unittest.TestCase):
    def setUp(self):
        self.db = memory_db(self)

    def test_csv_keeps_the_old_times(self):
        text = "actor,action,entity,details,created_at\nolga,INSERT,pallet:9,{},2019-03-01T08:00:00+00:00\n,UPDATE,pallet:9,,2019-03-02T08:00:00+00:00\n"
        self.assertEqual(CsvAuditImporter(self.db.conn).load(text), 2)
        rows = legacy_writes(self.db)
        self.assertEqual([(row["actor"], row["action"], row["created_at"][:10]) for row in rows],
                         [("olga", "INSERT", "2019-03-01"), ("legacy", "UPDATE", "2019-03-02")])

    def test_json_lines(self):
        text = '{"action": "parcel.scanned", "entity": "shipment:3"}\n\n{"actor": "dhl", "action": "parcel.delivered", "entity": "shipment:3"}\n'
        self.assertEqual(JsonAuditImporter(self.db.conn, clock=fixed_clock).load(text), 2)
        self.assertEqual([row["action"] for row in history(self.db, "shipment:3")], ["parcel.scanned", "parcel.delivered"])


if __name__ == "__main__":
    unittest.main()
