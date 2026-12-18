"""Page figures: which paths sessions viewed, where they came in and left, which pages are slow.

Only page views count here (Event.is_page_view): failed requests are in no page figure.

- top pages: the paths viewed by the most sessions (a session counts once per path however often
  it viewed it); ties by more views in total, then by path;
- entry pages: a session's entry page is its first page view, its exit page its last; a session
  without page views has neither. Ranked by sessions, ties by path;
- slowest pages: paths with at least MIN_VIEWS page views, by the 95th percentile of their
  response time (stats.percentile, nearest rank), slowest first; ties by path.
"""

from .stats import percentile, ranked

MIN_VIEWS = 20


class Tally:
    """Distinct members per key: add(key, member) any number of times, count(key) counts each
    member once."""

    def __init__(self):
        self._members = {}

    def add(self, key, member):
        members = self._members.setdefault(key, [])
        if member not in members:
            members.append(member)

    def count(self, key):
        return len(self._members.get(key, ()))

    def keys(self):
        return list(self._members)


def page_stats(sessions):
    """{path: (sessions, views)}: how many distinct sessions viewed each path, and how many page
    views it had."""
    views = {}
    visitors = Tally()
    for session in sessions:
        for event in session.page_views:
            views[event.path] = views.get(event.path, 0) + 1
            visitors.add(event.path, session)
    return {path: (visitors.count(path), views[path]) for path in views}


def top_pages(stats, n):
    """[{path, sessions, views}] of the n paths viewed by the most sessions; see the module docstring."""
    ordered = sorted(stats.items(), key=lambda item: (-item[1][0], -item[1][1], item[0]))
    return [{"path": path, "sessions": count, "views": views} for path, (count, views) in ordered[:n]]


def entry_pages(sessions, n):
    """[{path, sessions}] of the n most common entry pages."""
    counts = {}
    for session in sessions:
        views = session.page_views
        if views:
            counts[views[0].path] = counts.get(views[0].path, 0) + 1
    return [{"path": path, "sessions": count} for path, count in ranked(counts, n)]


def exit_pages(sessions, n):
    """[{path, sessions}] of the n most common exit pages."""
    counts = {}
    for session in sessions:
        views = session.page_views
        if views:
            counts[views[-1].path] = counts.get(views[-1].path, 0) + 1
    return [{"path": path, "sessions": count} for path, count in ranked(counts, n)]


def slowest_pages(sessions, n, min_views=MIN_VIEWS):
    """[{path, p95_ms, views}] of the n slowest pages with at least min_views page views."""
    times = {}
    for session in sessions:
        for event in session.page_views:
            times.setdefault(event.path, []).append(event.ms)
    rows = [(path, percentile(values, 95), len(values)) for path, values in times.items() if len(values) >= min_views]
    rows.sort(key=lambda row: (-row[1], row[0]))
    return [{"path": path, "p95_ms": p95, "views": views} for path, p95, views in rows[:n]]
