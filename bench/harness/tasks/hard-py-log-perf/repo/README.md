# logstat

The nightly traffic report of the shop's access log: sessions, page views, bounce rate, session
length, the busiest moment, and the top pages and users. The report is mailed to the team every
morning and its JSON goes to the dashboard, so its figures must not change from one release to
the next unless a rule below changes.

    python -m logstat report /var/log/shop/access-2026-03-14.log
    python -m logstat report access.log --json --top 20
    python -m logstat sessions access.log --user u00042

## The log

One request a line: a UTC timestamp to the second, then `key=value` fields in any order.

    2026-03-14T08:12:03Z user=u123 path=/products/42 status=200 ms=34

`user`, `path` and `status` are required, `ms` (the response time) is optional. Blank lines and
`#` comments are skipped; other lines that do not parse are counted as malformed. The lines are
roughly in time order: the web servers write their own files and the merge is not exact, so a
user's requests can be a second or two out of order.

## The rules

**Sessions.** A user's requests are taken in timestamp order (requests of the same user in the
same second keep the order of the log). A session ends when the user's next request comes more
than 30 minutes (1,800 seconds) after the previous one; exactly 30 minutes later still continues
it. A request for the same path in the same second as an earlier request of the same session is
a duplicate (a double click, a client retry) and is dropped: only the first one in the log counts.
A user's sessions are numbered from 1 (`u123#1`, `u123#2`, ...), and the report lists sessions by
start time, then user.

**Page views.** A request with a status below 400 is a page view. A failed request (4xx, 5xx)
keeps its session alive, but is in no page figure. A session's entry page is its first page view
and its exit page its last; a session without page views has neither.

**Figures.**

- bounce rate: the share of sessions with exactly one page view, to 4 decimals (0.0 without
  sessions);
- session length: from the first request to the last (0 for one request); the median, and the
  90th percentile by nearest rank;
- the busiest moment: the most sessions going on in the same second, a session being active from
  its first request to its last, both included, and the first second that many were;
- top pages: by the number of sessions that viewed the page (each session once), ties by more page
  views, then by path; entry and exit pages by sessions, ties by path;
- top users: by number of sessions, ties by more active time (the sum of their sessions'
  lengths), then by user id;
- slowest pages: pages with at least 20 page views, by the 95th percentile of their response time
  (nearest rank), slowest first, ties by path.

The modules' docstrings say the same in more detail: `events.py`, `sessions.py`, `pages.py`,
`users.py`, `concurrency.py`, `stats.py` and `report.py`.

## Development

    python -m unittest

`samples/access-sample.log` is a small anonymised day of the shop's log, and
`tests/data/sample-report.json` the report of it that every release must still produce.
