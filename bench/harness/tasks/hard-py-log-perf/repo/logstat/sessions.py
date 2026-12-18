"""Sessions: a user's visits, cut out of the stream of events.

sessionize() follows these rules:

- The events of each user are taken in timestamp order; events of a user with the same
  timestamp keep the order they had in the input.
- A session ends when the user's next event comes more than `gap` seconds after the previous one
  (exactly `gap` seconds later still continues it). The default gap is 30 minutes.
- Within a session, a request for the same path in the same second as an earlier request of that
  session is a duplicate (a double click, a retry) and is dropped; only the first one counts.
- A user's sessions are numbered from 1 in time order; a session's id is 'user#number'.
- Sessions come out ordered by start time, then by user id.
"""

from dataclasses import dataclass, field

DEFAULT_GAP = 30 * 60


@dataclass
class Session:
    """One visit: the user, its number among the user's sessions, and its events in order."""

    user: str
    number: int
    events: list = field(default_factory=list)

    @property
    def id(self):
        return f"{self.user}#{self.number}"

    @property
    def start(self):
        return self.events[0].ts

    @property
    def end(self):
        return self.events[-1].ts

    @property
    def duration(self):
        """Seconds from the first event to the last; 0 for a session of one event."""
        return self.end - self.start

    @property
    def page_views(self):
        """The events of the session that are page views, in order."""
        return [event for event in self.events if event.is_page_view]


def sessionize(events, gap=DEFAULT_GAP):
    """(sessions, duplicates): the sessions of some events by the rules of this module, and the
    number of duplicate events dropped."""
    sessions = []
    duplicates = 0
    for user in _users(events):
        number = 0
        current = None
        for event in _events_of(events, user):
            if current is None or event.ts - current.events[-1].ts > gap:
                number += 1
                current = Session(user, number)
                sessions.append(current)
            if _is_duplicate(current, event):
                duplicates += 1
                continue
            current.events.append(event)
    sessions.sort(key=lambda session: (session.start, session.user))
    return sessions, duplicates


def _users(events):
    """The users of some events, in the order they first appear."""
    users = []
    for event in events:
        if event.user not in users:
            users.append(event.user)
    return users


def _events_of(events, user):
    """The events of one user in timestamp order; equal timestamps keep their input order."""
    return sorted((event for event in events if event.user == user), key=lambda event: event.ts)


def _is_duplicate(session, event):
    """Whether the session already has a request for the event's path in the event's second."""
    return any(earlier.path == event.path and earlier.ts == event.ts for earlier in session.events)
