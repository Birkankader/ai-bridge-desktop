"""Synthetic access logs for hard-py-log-perf (used by verify.py and to make the repo's sample).

Only random.Random(seed).random() is used, so a seed gives the same log on every Python 3.
"""

import random
from datetime import datetime, timezone

DAY = int(datetime(2026, 3, 14, tzinfo=timezone.utc).timestamp())

PATHS = (
    ["/", "/search", "/cart", "/checkout", "/checkout/pay", "/account", "/account/orders", "/login", "/logout"]
    + [f"/products/{n}" for n in range(1, 241)]
    + [f"/categories/{name}" for name in ("garden", "kitchen", "tools", "lighting", "outdoor", "bath", "storage", "paint")]
    + [f"/help/{topic}" for topic in ("returns", "delivery", "payment", "warranty", "contact")]
)


class Draw:
    def __init__(self, seed):
        self.rng = random.Random(seed)

    def real(self):
        return self.rng.random()

    def below(self, n):
        return int(self.rng.random() * n)

    def between(self, low, high):
        return low + self.below(high - low + 1)

    def chance(self, p):
        return self.rng.random() < p

    def pick(self, seq):
        return seq[self.below(len(seq))]

    def skewed(self, seq, power=3):
        return seq[int(len(seq) * self.rng.random() ** power)]


def stamp(ts):
    return datetime.fromtimestamp(ts, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def line(draw, ts, user, path, status, ms):
    fields = [f"user={user}", f"path={path}", f"status={status}"]
    if not draw.chance(0.03):
        fields.append(f"ms={ms}")
    if draw.chance(0.1):
        fields = [fields[i] for i in sorted(range(len(fields)), key=lambda _: draw.real())]
    return f"{stamp(ts)} " + " ".join(fields)


def status_of(draw):
    r = draw.real()
    if r < 0.86:
        return 200
    if r < 0.90:
        return 304
    if r < 0.92:
        return 301
    if r < 0.965:
        return 404
    if r < 0.985:
        return 500
    return 503


def generate(seed, users, *, span=86400, monitors=((2, "lb-health"), (60, "uptime-monitor")), gap=1800,
             paths=None, malformed=0.0005, max_events=5, same_second=0.03, duplicate=0.03):
    """Log lines of one day: `users` visitors and the given monitors, nearly in time order."""
    draw = Draw(seed)
    paths = paths or PATHS
    records = []  # (order key, sequence, line)

    def emit(ts, user, path, status, ms):
        records.append((ts + draw.between(-2, 2), len(records), line(draw, ts, user, path, status, ms)))

    for number in range(1, users + 1):
        user = f"u{number:05d}" if draw.chance(0.8) else f"guest-{draw.below(10**9):09d}"
        sessions = 1 + int(draw.real() ** 2 * 5)
        for _ in range(sessions):
            ts = DAY + draw.below(span)
            count = 1 + int(draw.real() ** 1.5 * max_events)
            path = "/" if draw.chance(0.3) else draw.skewed(paths)
            for index in range(count):
                status = status_of(draw)
                ms = 15 + int(draw.real() ** 4 * 2400)
                emit(ts, user, path, status, ms)
                if draw.chance(duplicate):
                    emit(ts, user, path, status_of(draw), 15 + draw.below(300))
                if index == count - 1:
                    break
                r = draw.real()
                if r < same_second:
                    step = 0
                elif r < same_second + 0.02:
                    step = gap + draw.between(-1, 1)
                elif r < same_second + 0.03:
                    step = draw.between(gap + 2, 3 * gap)
                else:
                    step = 1 + int(draw.real() ** 2 * 400)
                ts += step
                if ts >= DAY + span:
                    break
                path = draw.skewed(paths)
    for every, name in monitors:
        for ts in range(DAY + draw.below(every), DAY + span, every):
            path = "/health" if draw.chance(0.7) else "/status"
            emit(ts, name, path, 503 if draw.chance(0.002) else 200, 2 + draw.below(20))
    for _ in range(int(len(records) * malformed)):
        bad = draw.pick([
            "2026-03-14T25:61:00Z user=u1 path=/ status=200",
            "2026-03-14 08:00:00 user=u1 path=/ status=200",
            "2026-03-14T08:00:00Z user=u1 path=/",
            "2026-03-14T08:00:00Z user=u1 path=/ status=OK",
            "2026-03-14T08:00:00Z user=u1 path=/ status=200 ms",
            "connection reset by peer",
        ])
        records.append((DAY + draw.below(span), len(records), bad))
    records.sort()
    lines = [text for _, _, text in records]
    for _ in range(3):
        lines.insert(draw.below(len(lines) + 1), draw.pick(["", "# rotated", "   "]))
    return lines
