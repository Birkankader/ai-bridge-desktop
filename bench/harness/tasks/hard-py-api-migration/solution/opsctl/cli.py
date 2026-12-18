"""The command line: python -m opsctl [--config FILE] [--dry-run] [--verbose] COMMAND [ARGS...].

Exit codes: what the handler returned (None is 0); 2 for an unknown command or a bad option.
"""

import functools
import inspect
import sys

from . import __version__, plugins
from . import commands as _builtin  # noqa: F401  (registers the built-in commands)
from .config import Config
from .context import Context
from .registry import UnknownCommand, commands, lookup, register


def describe(handler):
    """The docstring of a handler; for a functools.partial, the one of the function it wraps."""
    if isinstance(handler, functools.partial):
        handler = handler.func
    return inspect.getdoc(handler) or ""


def show_help(ctx, args):
    """List the commands, or describe one."""
    if args:
        ctx.say(describe(lookup(args[0])) or "(no description)")
        return 0
    for name, handler in sorted(commands().items()):
        doc = describe(handler)
        ctx.say(f"{name:<20} {doc.splitlines()[0] if doc else ''}".rstrip())
    return 0


register(show_help, name="help")
register(lambda ctx, args: ctx.say(f"opsctl {__version__}"), name="version")


def parse_options(argv):
    """(options, command, args) of the command line; options are the flags before the command."""
    options = {"config": None, "dry_run": False, "verbose": False}
    rest = list(argv)
    while rest and rest[0].startswith("--"):
        flag = rest.pop(0)
        if flag == "--dry-run":
            options["dry_run"] = True
        elif flag == "--verbose":
            options["verbose"] = True
        elif flag == "--config" and rest:
            options["config"] = rest.pop(0)
        else:
            raise ValueError(f"unknown option {flag}")
    if not rest:
        return options, "help", []
    return options, rest[0], rest[1:]


def main(argv=None, out=None, err=None):
    """Run the command line; returns the exit code."""
    err = err if err is not None else sys.stderr
    try:
        options, name, args = parse_options(sys.argv[1:] if argv is None else argv)
        config = Config.read(options["config"])
    except (ValueError, FileNotFoundError) as error:
        err.write(f"opsctl: {error}\n")
        return 2
    plugins.load(config.plugins)
    if config.legacy_names:
        from .contrib import legacy  # noqa: F401  (registers the old names)
    ctx = Context(out=out, err=err, config=config, dry_run=options["dry_run"], verbose=options["verbose"], command=name)
    try:
        handler = lookup(name)
    except UnknownCommand as error:
        err.write(f"opsctl: {error}; try 'opsctl help'\n")
        return 2
    result = handler(ctx, args)
    return 0 if result is None else result
