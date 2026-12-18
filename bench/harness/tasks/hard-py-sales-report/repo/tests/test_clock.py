import unittest
from datetime import date, datetime, timezone

from tillbook import clock, zones
from tillbook.errors import DataError, UnknownZone

UTC = timezone.utc


class ClockTest(unittest.TestCase):
    def test_parse_instant_converts_to_utc(self):
        self.assertEqual(clock.parse_instant("2026-03-04T08:15:00+09:00"), datetime(2026, 3, 3, 23, 15, tzinfo=UTC))
        self.assertEqual(clock.parse_instant("2026-03-04T08:15:00Z"), datetime(2026, 3, 4, 8, 15, tzinfo=UTC))
        self.assertEqual(clock.parse_instant("2026-03-04T20:00:00-07:00"), datetime(2026, 3, 5, 3, 0, tzinfo=UTC))

    def test_parse_instant_needs_an_offset(self):
        with self.assertRaises(DataError):
            clock.parse_instant("2026-03-04T08:15:00")
        with self.assertRaises(DataError):
            clock.parse_instant("yesterday")

    def test_business_day(self):
        tokyo = zones.get_zone("Asia/Tokyo")
        phoenix = zones.get_zone("America/Phoenix")
        instant = datetime(2026, 3, 3, 23, 15, tzinfo=UTC)
        self.assertEqual(clock.business_day(instant, tokyo), date(2026, 3, 4))
        self.assertEqual(clock.business_day(instant, phoenix), date(2026, 3, 3))
        self.assertEqual(clock.local_hour(instant, tokyo), 8)

    def test_day_window(self):
        start, end = clock.day_window(date(2026, 3, 4))
        self.assertEqual((start, end), (datetime(2026, 3, 4, tzinfo=UTC), datetime(2026, 3, 5, tzinfo=UTC)))
        start, end = clock.day_window(date(2026, 3, 4), zones.get_zone("Asia/Tokyo"))
        self.assertEqual(start, datetime(2026, 3, 3, 15, tzinfo=UTC))
        self.assertEqual(end, datetime(2026, 3, 4, 15, tzinfo=UTC))

    def test_days_between(self):
        days = list(clock.days_between(date(2026, 2, 27), date(2026, 3, 2)))
        self.assertEqual(len(days), 4)
        self.assertEqual(days[-1], date(2026, 3, 2))
        self.assertEqual(list(clock.days_between(date(2026, 3, 2), date(2026, 3, 1))), [])


class ZonesTest(unittest.TestCase):
    def test_offsets(self):
        self.assertEqual(zones.offset_label("Asia/Tokyo"), "+09:00")
        self.assertEqual(zones.offset_label("America/Phoenix"), "-07:00")
        self.assertEqual(zones.offset_label("Asia/Kolkata"), "+05:30")
        self.assertIs(zones.get_zone("Asia/Tokyo"), zones.get_zone("Asia/Tokyo"))

    def test_unknown_zone(self):
        with self.assertRaises(UnknownZone):
            zones.get_zone("Europe/Berlin")


if __name__ == "__main__":
    unittest.main()
