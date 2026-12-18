import unittest

from harbor.jobs import archive, maintenance, retention
from tests.support import memory_db, seed_entries


class JobsTest(unittest.TestCase):
    def setUp(self):
        self.db = memory_db(self)
        seed_entries(self.db.conn, [
            ("a", "order.created", "order:1", "2001-01-01T00:00:00+00:00"),
            ("b", "scanner.heartbeat", "scanner:4", "2030-01-01T00:00:00+00:00"),
            ("c", "order.created", "order:2", "2030-01-02T00:00:00+00:00"),
        ])

    def test_archive_then_trim(self):
        copied, removed = archive.archive_and_trim(self.db.conn, "2020-01-01")
        self.assertEqual((copied, removed), (1, 1))
        self.assertEqual(archive.archive_size(self.db.conn), 1)
        self.assertEqual(archive.copy_to_archive(self.db.conn, "2020-01-01"), 0)

    def test_retention(self):
        self.assertEqual(retention.retention_report(self.db)["audit_log"], 1)
        self.assertEqual(retention.purge_old_entries(self.db), 1)

    def test_nightly_cleanup_drops_heartbeats(self):
        maintenance.nightly_cleanup(self.db.conn)
        actions = [row[0] for row in self.db.query("SELECT action FROM audit_log ORDER BY id")]
        self.assertEqual(actions, ["order.created", "order.created"])
        maintenance.rebuild_indexes(self.db.conn)


if __name__ == "__main__":
    unittest.main()
