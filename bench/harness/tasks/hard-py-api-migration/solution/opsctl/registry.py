"""The command registry of opsctl.

A command is a handler registered under a name. The command line (cli.py) looks the name up and
calls the handler with a Context and the rest of the arguments:

    from opsctl.registry import register

    def hello(ctx, args):
        \"\"\"Say hello.\"\"\"
        ctx.say("hello " + (args[0] if args else "world"))

    register(hello)

A handler is any callable taking (ctx, args) that returns an exit code; None means 0. A name is
what users type: lower case letters, digits, '-' and '_', starting with a letter. The built-in
commands register themselves when opsctl.commands is imported; plugins when plugins.py installs
them.
"""

import re

_NAME = re.compile(r"[a-z][a-z0-9_-]*\Z")
_commands = {}


class RegistryError(Exception):
    """Base class of the registry's errors."""


class DuplicateCommand(RegistryError):
    """A command with this name is already registered."""

    def __init__(self, name):
        self.name = name
        super().__init__(f"a command named {name!r} is already registered")


class UnknownCommand(RegistryError, LookupError):
    """No command has this name."""

    def __init__(self, name):
        self.name = name
        super().__init__(f"no command named {name!r}")


def register(handler, *, name=None):
    """Register `handler` as a command, and return `handler`.

    name: what users type; the handler's __name__ when not given. A functools.partial, a lambda or
    an object with __call__ needs a name, and so does a function whose name is not the command's.

    Raises ValueError for a name users could not type, TypeError when `handler` is not callable,
    and DuplicateCommand when the name is taken."""
    if not callable(handler):
        raise TypeError(f"the handler {handler!r} is not callable")
    if name is None:
        name = handler.__name__
    if not isinstance(name, str) or not _NAME.match(name):
        raise ValueError(f"invalid command name {name!r}")
    if name in _commands:
        raise DuplicateCommand(name)
    _commands[name] = handler
    return handler


def alias(new_name, existing):
    """Register the handler of the command `existing` under `new_name` as well; returns it."""
    return register(lookup(existing), name=new_name)


def register_many(pairs):
    """Register (name, handler) pairs, in order."""
    for name, handler in pairs:
        register(handler, name=name)


def lookup(name):
    """The handler of the command `name`; UnknownCommand if there is none."""
    try:
        return _commands[name]
    except KeyError:
        raise UnknownCommand(name) from None


def unregister(name):
    """Remove the command `name`; UnknownCommand if there is none."""
    lookup(name)
    del _commands[name]


def is_registered(name):
    return name in _commands


def commands():
    """{name: handler} of every command, in the order they were registered (a copy)."""
    return dict(_commands)


def names():
    """The names of every command, sorted."""
    return sorted(_commands)


def snapshot():
    """The registry's current content, for restore(); tests use the pair to stay isolated."""
    return dict(_commands)


def restore(saved):
    """Put back the content a snapshot() took."""
    _commands.clear()
    _commands.update(saved)
