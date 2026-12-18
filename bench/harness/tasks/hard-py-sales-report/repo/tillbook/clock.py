"""Instants, local times and business days.

tillbook keeps every instant as an aware datetime in UTC. Local time only matters at the edges:
reading an export (the tills write their timestamps with the store's offset), deciding which
business day something belongs to, and printing hours in a report.

A store's business day is its local calendar day: from 00:00 (included) to 24:00 (excluded) in
the store's time zone. See the README, "Business days".
"""

from datetime import date, datetime, time, timedelta, timezone

from .errors import DataError

UTC = timezone.utc


def parse_instant(text, *, source=None, line=None):
    """An ISO 8601 timestamp with an offset ('2026-03-04T08:15:00+09:00', or 'Z' for UTC) as an
    aware datetime in UTC. A timestamp without an offset is refused: the tills always write one,
    and guessing the zone is how orders end up on the wrong day."""
    if not isinstance(text, str):
        raise DataError(f"timestamp must be a string, not {type(text).__name__}", source=source, line=line)
    value = text.strip()
    if value.endswith(("Z", "z")):
        value = value[:-1] + "+00:00"
    try:
        instant = datetime.fromisoformat(value)
    except ValueError:
        raise DataError(f"not an ISO 8601 timestamp: {text!r}", source=source, line=line) from None
    if instant.tzinfo is None or instant.utcoffset() is None:
        raise DataError(f"timestamp {text!r} has no UTC offset", source=source, line=line)
    return instant.astimezone(UTC)


def format_instant(instant, zone=UTC):
    """`instant` as ISO 8601 text with the offset of `zone`, to the second:
    '2026-03-04T08:15:00+09:00'."""
    return instant.astimezone(zone).isoformat(timespec="seconds")


def to_local(instant, zone):
    """`instant` as an aware datetime in `zone`."""
    if instant.tzinfo is None:
        raise ValueError("instants are aware datetimes")
    return instant.astimezone(zone)


def business_day(instant, zone):
    """The business day `instant` belongs to at a store in `zone`: its local calendar date."""
    return to_local(instant, zone).date()


def local_hour(instant, zone):
    """The hour (0-23) on the store's clock at `instant`."""
    return to_local(instant, zone).hour


def day_window(day, zone=UTC):
    """The instants of the calendar day `day` in `zone`, as a pair (start, end) of aware UTC
    datetimes: start is that day's local midnight and end the next one, so an instant t is on
    the day when start <= t < end.

    zone defaults to UTC, for days that are nobody's local day, such as the day an export was
    made."""
    start = datetime.combine(day, time.min, tzinfo=zone)
    end = datetime.combine(day + timedelta(days=1), time.min, tzinfo=zone)
    return start.astimezone(UTC), end.astimezone(UTC)


def parse_day(text):
    """A date written as YYYY-MM-DD."""
    try:
        return date.fromisoformat(text.strip())
    except (AttributeError, ValueError):
        raise DataError(f"not a date (YYYY-MM-DD): {text!r}") from None


def days_between(first, last):
    """Every date from `first` to `last`, both included; empty when last is before first."""
    day = first
    while day <= last:
        yield day
        day += timedelta(days=1)
