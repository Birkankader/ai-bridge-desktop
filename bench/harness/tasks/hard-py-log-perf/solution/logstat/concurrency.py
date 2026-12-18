"""How many sessions were going on at once.

A session is active from its first event to its last, both included: a session of one event is
active for that second, and a session that starts in the second another one ends overlaps it.
"""

import bisect


def active_at(sessions, ts):
    """The number of sessions active at second `ts`."""
    return sum(1 for session in sessions if session.start <= ts <= session.end)


def peak_concurrency(sessions):
    """(peak, when): the most sessions active in the same second, and the first second that many
    were; (0, None) without sessions."""
    starts = sorted(session.start for session in sessions)
    ends = sorted(session.end for session in sessions)
    peak, when = 0, None
    for start in starts:
        # The count only rises at a start, so the first second of the peak is a start.
        active = bisect.bisect_right(starts, start) - bisect.bisect_left(ends, start)
        if active > peak:
            peak, when = active, start
    return peak, when
