import unittest

from logstat.sessions import sessionize

from .helpers import BASE, event, ids, paths


class SessionizeTest(unittest.TestCase):
    def test_gap(self):
        sessions, _ = sessionize([
            event(0, "a", "/"),
            event(1800, "a", "/cart"),
            event(3601, "a", "/checkout"),
        ])
        self.assertEqual(ids(sessions), ["a#1", "a#2"])
        self.assertEqual(paths(sessions[0]), ["/", "/cart"])
        self.assertEqual(sessions[0].duration, 1800)
        self.assertEqual(sessions[1].duration, 0)

    def test_out_of_order_lines(self):
        sessions, _ = sessionize([event(5, "a", "/b"), event(3, "a", "/a"), event(9, "a", "/c")])
        self.assertEqual(paths(sessions[0]), ["/a", "/b", "/c"])

    def test_order_of_sessions(self):
        sessions, _ = sessionize([
            event(100, "b", "/"),
            event(0, "c", "/"),
            event(100, "a", "/"),
            event(4000, "c", "/"),
        ])
        self.assertEqual(ids(sessions), ["c#1", "a#1", "b#1", "c#2"])
        self.assertEqual(sessions[0].start, BASE)

    def test_duplicates(self):
        sessions, duplicates = sessionize([
            event(0, "a", "/", status=502),
            event(0, "a", "/", status=200),
            event(0, "b", "/"),
            event(1, "a", "/"),
        ])
        self.assertEqual(duplicates, 1)
        self.assertEqual([e.status for e in sessions[0].events], [502, 200])
        self.assertEqual(paths(sessions[0]), ["/", "/"])

    def test_custom_gap(self):
        sessions, _ = sessionize([event(0, "a", "/"), event(61, "a", "/")], gap=60)
        self.assertEqual(ids(sessions), ["a#1", "a#2"])

    def test_page_views(self):
        sessions, _ = sessionize([event(0, "a", "/", 200), event(5, "a", "/x", 404), event(9, "a", "/y", 301)])
        self.assertEqual([e.path for e in sessions[0].page_views], ["/", "/y"])

    def test_no_events(self):
        self.assertEqual(sessionize([]), ([], 0))


if __name__ == "__main__":
    unittest.main()
