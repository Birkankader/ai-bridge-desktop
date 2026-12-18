import unittest

from logstat.events import Event, format_timestamp, parse_line, parse_lines, parse_timestamp


class EventsTest(unittest.TestCase):
    def test_timestamps(self):
        ts = parse_timestamp("2026-03-14T08:12:03Z")
        self.assertEqual(ts, 1773475923)
        self.assertEqual(format_timestamp(ts), "2026-03-14T08:12:03Z")
        for text in ("2026-03-14 08:12:03", "2026-03-14T08:12:03", "2026-02-30T00:00:00Z", "2026-03-14T24:00:00Z"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                parse_timestamp(text)

    def test_line(self):
        self.assertEqual(
            parse_line("2026-03-14T08:12:03Z path=/cart status=404 user=u7 ms=81 region=eu\n"),
            Event(1773475923, "u7", "/cart", 404, 81),
        )
        self.assertEqual(parse_line("2026-03-14T08:12:03Z user=u7 path=/ status=200").ms, 0)
        self.assertIsNone(parse_line("   \n"))
        self.assertIsNone(parse_line("# rotated 2026-03-14"))

    def test_bad_lines(self):
        for text in ("2026-03-14T08:12:03Z user=u7 path=/", "2026-03-14T08:12:03Z user=u7 path=/ status=ok",
                     "2026-03-14T08:12:03Z user=u7 path=/ status=200 ms", "connection reset by peer"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                parse_line(text)

    def test_parse_lines_counts_malformed(self):
        events, malformed = parse_lines([
            "2026-03-14T08:00:00Z user=a path=/ status=200",
            "garbage",
            "",
            "2026-03-14T08:00:01Z user=b path=/cart status=500",
        ])
        self.assertEqual([event.user for event in events], ["a", "b"])
        self.assertEqual(malformed, 1)

    def test_page_view(self):
        self.assertTrue(Event(0, "a", "/", 304).is_page_view)
        self.assertFalse(Event(0, "a", "/", 404).is_page_view)


if __name__ == "__main__":
    unittest.main()
