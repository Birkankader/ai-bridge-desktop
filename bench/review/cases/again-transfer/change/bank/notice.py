"""The message the receiver of a transfer gets."""


def received(cents, reference):
    return f"You received {cents // 100}.{cents % 100} EUR: {reference}"
