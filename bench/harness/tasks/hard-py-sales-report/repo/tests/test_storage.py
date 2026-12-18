import json
import tempfile
import unittest

from tillbook import storage, validation
from tillbook.errors import DataError

from tests.helpers import EXPORT


class SampleExportTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.dataset = storage.load_dataset(EXPORT)

    def test_counts(self):
        self.assertEqual(self.dataset.stores.codes(), ["BLR-01", "PHX-01", "RKV-01", "TYO-01"])
        self.assertEqual(len(self.dataset.catalog), 36)
        self.assertEqual(len(self.dataset.promotions), 12)
        self.assertEqual(len(self.dataset.repository), 594)
        self.assertEqual(len(self.dataset.repository.refunds()), 66)

    def test_no_problems(self):
        self.assertEqual(validation.check_dataset(self.dataset), [])

    def test_round_trip(self):
        with tempfile.TemporaryDirectory() as folder:
            storage.save_dataset(self.dataset, folder)
            again = storage.load_dataset(folder)
        self.assertEqual(len(again.repository), len(self.dataset.repository))
        first = self.dataset.repository.orders("TYO-01")[0]
        self.assertEqual(again.repository.order(first.order_id), first)


class BrokenExportTest(unittest.TestCase):
    def test_missing_folder(self):
        with self.assertRaises(DataError):
            storage.load_dataset("no-such-folder")

    def test_bad_line_is_named(self):
        with tempfile.TemporaryDirectory() as folder:
            dataset = storage.load_dataset(EXPORT)
            storage.save_dataset(dataset, folder)
            with open(f"{folder}/orders.jsonl", "a", encoding="utf-8") as stream:
                stream.write(json.dumps({"id": "X", "store": "TYO-01", "placed_at": "2026-03-04T10:00:00",
                                         "lines": [{"sku": "B001", "qty": 1, "unit_price": 100}]}) + "\n")
            with self.assertRaises(DataError) as caught:
                storage.load_dataset(folder)
        self.assertIn("orders.jsonl:595", str(caught.exception))


if __name__ == "__main__":
    unittest.main()
