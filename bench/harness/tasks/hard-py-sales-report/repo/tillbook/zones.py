"""The time zones a store can be in.

Only zones without daylight saving time are listed: each is a fixed offset from UTC, so local
time never jumps and a business day is always 24 hours long. Every store of the chain is in one
of them. A store in a zone with daylight saving would need real time zone rules first (see the
README, "Time zones").

The standard library's zoneinfo is not used on purpose: it needs the tzdata package on Windows,
and the back-office machines that run the reports must not depend on it.
"""

from datetime import timedelta, timezone

from .errors import UnknownZone

# Offsets from UTC in minutes, east positive.
_OFFSETS_MINUTES = {
    "UTC": 0,
    "Africa/Accra": 0,
    "Atlantic/Reykjavik": 0,
    "Africa/Nairobi": 180,
    "Europe/Istanbul": 180,
    "Asia/Dubai": 240,
    "Asia/Karachi": 300,
    "Asia/Kolkata": 330,
    "Asia/Kathmandu": 345,
    "Asia/Dhaka": 360,
    "Asia/Bangkok": 420,
    "Asia/Singapore": 480,
    "Asia/Tokyo": 540,
    "Australia/Brisbane": 600,
    "America/Bogota": -300,
    "America/Lima": -300,
    "America/Regina": -360,
    "America/Phoenix": -420,
    "Pacific/Honolulu": -600,
}

_ZONES = {}


def get_zone(name):
    """The tzinfo of a zone name, a fixed-offset datetime.timezone named after the zone.

    The same object is returned for the same name. UnknownZone for a name not listed here."""
    zone = _ZONES.get(name)
    if zone is None:
        try:
            minutes = _OFFSETS_MINUTES[name]
        except KeyError:
            raise UnknownZone(name) from None
        zone = timezone(timedelta(minutes=minutes), name)
        _ZONES[name] = zone
    return zone


def zone_names():
    """Every supported zone name, sorted."""
    return sorted(_OFFSETS_MINUTES)


def offset_minutes(name):
    """The offset of a zone from UTC in minutes, east positive."""
    get_zone(name)
    return _OFFSETS_MINUTES[name]


def offset_label(name):
    """The offset of a zone as text: '+09:00' for Asia/Tokyo, '-07:00' for America/Phoenix,
    '+05:30' for Asia/Kolkata."""
    minutes = offset_minutes(name)
    sign = "-" if minutes < 0 else "+"
    hours, rest = divmod(abs(minutes), 60)
    return f"{sign}{hours:02d}:{rest:02d}"
