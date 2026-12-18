"""How many sessions were going on at once.

A session is active from its first event to its last, both included: a session of one event is
active for that second, and a session that starts in the second another one ends overlaps it.
"""


def active_at(sessions, ts):
    """The number of sessions active at second `ts`."""
    return sum(1 for session in sessions if session.start <= ts <= session.end)


def peak_concurrency(sessions):
    """(peak, when): the most sessions active in the same second, and the first second that many
    were; (0, None) without sessions."""
    peak, when = 0, None
    for session in sorted(sessions, key=lambda session: session.start):
        active = active_at(sessions, session.start)
        if active > peak:
            peak, when = active, session.start
    return peak, when
