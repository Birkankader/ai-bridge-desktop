"""Newsletter subscriptions."""

from validation import is_valid_email


def subscribe(addresses):
    """Subscribe every valid address once; return (subscribed, rejected)."""
    subscribed, rejected = [], []
    for address in addresses:
        address = address.strip()
        if is_valid_email(address) and address.lower() not in subscribed:
            subscribed.append(address.lower())
        elif not is_valid_email(address):
            rejected.append(address)
    return subscribed, rejected
