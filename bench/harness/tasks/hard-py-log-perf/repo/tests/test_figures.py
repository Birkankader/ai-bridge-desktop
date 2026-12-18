import unittest

from logstat import concurrency, pages, stats, users
from logstat.sessions import sessionize

from .helpers import BASE, event


def sessions_of(*events):
    return sessionize(list(events))[0]


class StatsTest(unittest.TestCase):
    def test_median(self):
        self.assertIsNone(stats.median([]))
        self.assertEqual(stats.median([5, 1, 3]), 3)
        self.assertEqual(stats.median([4, 1, 3, 2]), 2.5)

    def test_percentile(self):
        self.assertIsNone(stats.percentile([], 90))
        self.assertEqual(stats.percentile([15, 20, 35, 40, 50], 30), 20)
        self.assertEqual(stats.percentile([1, 2], 50), 1)

    def test_ratio(self):
        self.assertEqual(stats.ratio(1, 3), 0.3333)
        self.assertEqual(stats.ratio(1, 0), 0.0)


class PagesTest(unittest.TestCase):
    def test_top_pages_count_sessions_once(self):
        sessions = sessions_of(
            event(0, "a", "/"), event(5, "a", "/"), event(9, "a", "/cart"),
            event(0, "b", "/cart"), event(3, "b", "/broken", 500),
        )
        stats_ = pages.page_stats(sessions)
        self.assertEqual(stats_, {"/": (1, 2), "/cart": (2, 2)})
        self.assertEqual([row["path"] for row in pages.top_pages(stats_, 5)], ["/cart", "/"])

    def test_top_page_ties(self):
        stats_ = {"/b": (2, 5), "/a": (2, 5), "/c": (2, 6), "/d": (3, 1)}
        self.assertEqual([row["path"] for row in pages.top_pages(stats_, 3)], ["/d", "/c", "/a"])

    def test_entry_and_exit(self):
        sessions = sessions_of(
            event(0, "a", "/x", 404), event(1, "a", "/"), event(2, "a", "/cart"),
            event(0, "b", "/"), event(0, "c", "/gone", 500),
        )
        self.assertEqual(pages.entry_pages(sessions, 5), [{"path": "/", "sessions": 2}])
        self.assertEqual(pages.exit_pages(sessions, 5), [{"path": "/", "sessions": 1}, {"path": "/cart", "sessions": 1}])

    def test_slowest_pages(self):
        sessions = sessions_of(*[event(i, "a", "/slow", ms=100 + i) for i in range(20)],
                               *[event(i, "b", "/fast", ms=5) for i in range(25)],
                               *[event(i, "c", "/rare", ms=9000) for i in range(3)])
        self.assertEqual(pages.slowest_pages(sessions, 5), [
            {"path": "/slow", "p95_ms": 118, "views": 20},
            {"path": "/fast", "p95_ms": 5, "views": 25},
        ])


class UsersTest(unittest.TestCase):
    def test_top_users(self):
        sessions = sessions_of(
            event(0, "a", "/"), event(100, "a", "/"), event(5000, "a", "/"),
            event(0, "b", "/"), event(400, "b", "/"), event(9000, "b", "/"),
            event(0, "c", "/"),
        )
        self.assertEqual(users.top_users(sessions, 2), [
            {"user": "b", "sessions": 2, "active_seconds": 400},
            {"user": "a", "sessions": 2, "active_seconds": 100},
        ])
        self.assertEqual(users.user_totals(sessions)[0], ("a", 2, 100))


class ConcurrencyTest(unittest.TestCase):
    def test_peak(self):
        sessions = sessions_of(
            event(0, "a", "/"), event(100, "a", "/"),
            event(50, "b", "/"), event(60, "b", "/"),
            event(100, "c", "/"),
        )
        self.assertEqual(concurrency.peak_concurrency(sessions), (2, BASE + 50))
        self.assertEqual(concurrency.active_at(sessions, BASE + 100), 2)

    def test_empty(self):
        self.assertEqual(concurrency.peak_concurrency([]), (0, None))


if __name__ == "__main__":
    unittest.main()
