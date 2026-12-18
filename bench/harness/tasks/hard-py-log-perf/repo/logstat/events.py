"""Access log events.

A line of the access log looks like

    2026-03-14T08:12:03Z user=u123 path=/products/42 status=200 ms=34

a UTC timestamp to the second, then key=value fields separated by spaces, in any order. user,
path and status are required; ms, the response time in milliseconds, is optional (0 without it);
other keys are ignored. Blank lines and lines starting with # are skipped; any other line that
does not parse is counted as malformed and skipped.
"""

import calendar
import re
from dataclasses import dataclass
from datetime import datetime, timezone

_STAMP = re.compile(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ\Z")


@dataclass(frozen=True)
class Event:
    """One request: when (seconds since the epoch, UTC), who, what, how it went, how long it took."""

    ts: int
    user: str
    path: str
    status: int
    ms: int = 0

    @property
    def is_page_view(self):
        """Whether the request is a page view: it succeeded or was redirected (status below 400).
        A failed request keeps its session alive, but counts in no page figure."""
        return self.status < 400


def parse_timestamp(text):
    """Seconds since the epoch of a timestamp like 2026-03-14T08:12:03Z; ValueError otherwise."""
    if not _STAMP.match(text):
        raise ValueError(f"not a UTC timestamp: {text!r}")
    fields = (int(text[0:4]), int(text[5:7]), int(text[8:10]), int(text[11:13]), int(text[14:16]), int(text[17:19]))
    datetime(*fields)  # refuses 2026-02-30 and 25:00
    return calendar.timegm(fields)


def format_timestamp(ts):
    """The inverse of parse_timestamp."""
    return datetime.fromtimestamp(ts, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse_line(line):
    """The Event of a log line, or None for a blank or comment line; ValueError when it does not parse."""
    text = line.strip()
    if not text or text.startswith("#"):
        return None
    stamp, *fields = text.split()
    values = {}
    for field in fields:
        key, sep, value = field.partition("=")
        if not sep or not key:
            raise ValueError(f"not key=value: {field!r}")
        values[key] = value
    try:
        return Event(
            ts=parse_timestamp(stamp),
            user=values["user"],
            path=values["path"],
            status=int(values["status"]),
            ms=int(values.get("ms", 0)),
        )
    except KeyError as missing:
        raise ValueError(f"no {missing.args[0]}= field") from None


def parse_lines(lines):
    """(events, malformed): the events of some log lines in their order, and how many lines did
    not parse."""
    events = []
    malformed = 0
    for line in lines:
        try:
            event = parse_line(line)
        except ValueError:
            malformed += 1
            continue
        if event is not None:
            events.append(event)
    return events, malformed


def read_events(path):
    """parse_lines of a log file."""
    with open(path, encoding="utf-8") as stream:
        return parse_lines(stream)
