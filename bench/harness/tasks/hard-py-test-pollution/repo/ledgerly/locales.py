"""Number and currency conventions of the locales ledgerly writes for.

One locale is active at a time; `format_money` and friends use it when they are not
given one. `use_locale` changes it for the length of a `with` block.
"""

import contextlib
from dataclasses import dataclass


@dataclass(frozen=True)
class Conventions:
    decimal: str
    group: str
    symbol_first: bool
    symbol_space: bool
    percent_space: bool


LOCALES = {
    "en_US": Conventions(".", ",", True, False, False),
    "en_GB": Conventions(".", ",", True, False, False),
    "en_IE": Conventions(".", ",", True, False, False),
    "de_DE": Conventions(",", ".", False, True, True),
    "de_CH": Conventions(".", "'", True, True, False),
    "fr_FR": Conventions(",", " ", False, True, True),
    "sv_SE": Conventions(",", " ", False, True, True),
}

DEFAULT_LOCALE = "en_US"

_active = DEFAULT_LOCALE


class UnknownLocale(KeyError):
    """Raised for a locale ledgerly has no conventions for."""


def active_locale():
    """The name of the active locale."""
    return _active


def conventions(name=None):
    """The conventions of locale `name`, or of the active locale when `name` is None."""
    key = _active if name is None else name
    try:
        return LOCALES[key]
    except KeyError:
        raise UnknownLocale(key) from None


@contextlib.contextmanager
def use_locale(name):
    """Make `name` the active locale inside a `with` block; the previous one is active again after it."""
    global _active
    conventions(name)
    previous = _active
    _active = name
    try:
        yield name
    finally:
        _active = previous
