"""Small statistics the report needs."""

import math
import statistics


def median(values):
    """The median (the mean of the two middle values for an even count); None for no values."""
    if not values:
        return None
    return statistics.median(values)


def percentile(values, p):
    """The p-th percentile by nearest rank: the smallest value such that at least p percent of
    the values are at or below it. None for no values."""
    if not values:
        return None
    ordered = sorted(values)
    rank = max(1, math.ceil(p * len(ordered) / 100))
    return ordered[rank - 1]


def ratio(part, whole, digits=4):
    """part / whole rounded to `digits` decimals (Python's round); 0.0 when whole is 0."""
    if not whole:
        return 0.0
    return round(part / whole, digits)


def ranked(counts, n):
    """The n (key, count) pairs with the highest counts, ties by key; for {key: count}."""
    return sorted(counts.items(), key=lambda item: (-item[1], item[0]))[:n]
