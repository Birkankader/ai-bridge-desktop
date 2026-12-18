from logstat.events import Event, parse_timestamp

BASE = parse_timestamp("2026-03-14T08:00:00Z")


def event(seconds, user, path, status=200, ms=10):
    """An event `seconds` after 08:00:00 UTC on the sample day."""
    return Event(BASE + seconds, user, path, status, ms)


def ids(sessions):
    return [session.id for session in sessions]


def paths(session):
    return [event.path for event in session.events]
