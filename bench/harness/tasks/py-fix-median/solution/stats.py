"""Descriptive statistics for lists of numbers."""

from collections import Counter


def mean(values):
    """The arithmetic mean. Raises ValueError for an empty list."""
    if not values:
        raise ValueError("mean of an empty list")
    return sum(values) / len(values)


def median(values):
    """The middle value of the sorted values.

    For an even number of values it is the mean of the two middle values.
    Raises ValueError for an empty list.
    """
    if not values:
        raise ValueError("median of an empty list")
    ordered = sorted(values)
    middle = len(ordered) // 2
    if len(ordered) % 2 == 0:
        return (ordered[middle - 1] + ordered[middle]) / 2
    return ordered[middle]


def mode(values):
    """The most common value; the smallest one when several are equally common."""
    if not values:
        raise ValueError("mode of an empty list")
    counts = Counter(values)
    best = max(counts.values())
    return min(value for value, count in counts.items() if count == best)


def value_range(values):
    """The difference between the largest and the smallest value."""
    if not values:
        raise ValueError("range of an empty list")
    return max(values) - min(values)
