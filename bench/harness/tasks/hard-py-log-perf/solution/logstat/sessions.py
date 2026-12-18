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
    by_user = {}
    for event in events:
        by_user.setdefault(event.user, []).append(event)
    sessions = []
    duplicates = 0
    for user, mine in by_user.items():
        mine.sort(key=lambda event: event.ts)  # stable: equal timestamps keep their input order
        number = 0
        current = None
        seen = set()
        for event in mine:
            if current is None or event.ts - current.events[-1].ts > gap:
                number += 1
                current = Session(user, number)
                sessions.append(current)
                seen = set()
            key = (event.path, event.ts)
            if key in seen:
                duplicates += 1
                continue
            seen.add(key)
            current.events.append(event)
    sessions.sort(key=lambda session: (session.start, session.user))
    return sessions, duplicates
