"""Newsletter subscriptions."""

import re

_EMAIL = re.compile(r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}")


def subscribe(addresses):
    """Subscribe every valid address once; return (subscribed, rejected)."""
    subscribed, rejected = [], []
    for address in addresses:
        address = address.strip()
        if _EMAIL.fullmatch(address) and address.lower() not in subscribed:
            subscribed.append(address.lower())
        elif not _EMAIL.fullmatch(address):
            rejected.append(address)
    return subscribed, rejected
