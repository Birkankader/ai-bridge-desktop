"""The nightly report: every figure of a day's access log in one dict, as text or as JSON.

The keys, in this order:

    malformed, events, duplicates, users, sessions, page_views, errors, bounce_rate,
    median_session_seconds, p90_session_seconds, peak_concurrent_sessions, peak_at,
    top_pages, top_entry_pages, top_exit_pages, top_users, slowest_pages

- malformed: log lines that did not parse; events: the events that did (duplicates included);
- duplicates: events sessionize() dropped; users: users with a session;
- page_views, errors: kept events that are page views, and those that are not;
- bounce_rate: the share of sessions with exactly one page view (stats.ratio, 4 decimals);
- median_session_seconds and p90_session_seconds of the session durations (stats.median, and
  stats.percentile by nearest rank); None without sessions;
- peak_concurrent_sessions, peak_at: concurrency.peak_concurrency, the second as a timestamp;
- the lists: see pages.py and users.py; each has at most `top` entries.
"""

import json

from . import concurrency, pages, users
from .events import format_timestamp, parse_lines
from .sessions import DEFAULT_GAP, sessionize
from .stats import median, percentile, ratio


def nightly_report(events, *, top=10, gap=DEFAULT_GAP, malformed=0):
    """The report dict of some events (see the module docstring)."""
    sessions, duplicates = sessionize(events, gap)
    durations = [session.duration for session in sessions]
    views_per_session = [len(session.page_views) for session in sessions]
    peak, peak_at = concurrency.peak_concurrency(sessions)
    kept = sum(len(session.events) for session in sessions)
    return {
        "malformed": malformed,
        "events": len(events),
        "duplicates": duplicates,
        "users": len({session.user for session in sessions}),
        "sessions": len(sessions),
        "page_views": sum(views_per_session),
        "errors": kept - sum(views_per_session),
        "bounce_rate": ratio(sum(1 for count in views_per_session if count == 1), len(sessions)),
        "median_session_seconds": median(durations),
        "p90_session_seconds": percentile(durations, 90),
        "peak_concurrent_sessions": peak,
        "peak_at": format_timestamp(peak_at) if peak_at is not None else None,
        "top_pages": pages.top_pages(pages.page_stats(sessions), top),
        "top_entry_pages": pages.entry_pages(sessions, top),
        "top_exit_pages": pages.exit_pages(sessions, top),
        "top_users": users.top_users(sessions, top),
        "slowest_pages": pages.slowest_pages(sessions, top),
    }


def report_from_lines(lines, *, top=10, gap=DEFAULT_GAP):
    """The report of some log lines."""
    events, malformed = parse_lines(lines)
    return nightly_report(events, top=top, gap=gap, malformed=malformed)


def to_json(report):
    return json.dumps(report, indent=2) + "\n"


def to_text(report):
    """The report as the text the nightly mail carries."""
    lines = [
        "Traffic report",
        "",
        f"events           {report['events']} ({report['malformed']} malformed lines, {report['duplicates']} duplicates)",
        f"users            {report['users']}",
        f"sessions         {report['sessions']}",
        f"page views       {report['page_views']} ({report['errors']} failed requests)",
        f"bounce rate      {report['bounce_rate']:.2%}",
        f"median session   {_seconds(report['median_session_seconds'])}",
        f"90% of sessions  {_seconds(report['p90_session_seconds'])} or shorter",
        f"peak             {report['peak_concurrent_sessions']} sessions at {report['peak_at'] or '-'}",
    ]
    for title, key, columns in (
        ("Top pages", "top_pages", ("sessions", "views")),
        ("Entry pages", "top_entry_pages", ("sessions",)),
        ("Exit pages", "top_exit_pages", ("sessions",)),
        ("Top users", "top_users", ("sessions", "active_seconds")),
        ("Slowest pages (p95 ms)", "slowest_pages", ("p95_ms", "views")),
    ):
        lines += ["", title]
        rows = report[key]
        if not rows:
            lines.append("  (none)")
        for row in rows:
            name = row.get("path", row.get("user"))
            lines.append(f"  {name:<32}" + "".join(f"{row[column]:>10}" for column in columns))
    return "\n".join(lines) + "\n"


def _seconds(value):
    if value is None:
        return "-"
    minutes, seconds = divmod(value, 60)
    return f"{int(minutes)}m {seconds:04.1f}s"
