"""Decorators for command handlers."""

import functools
import time

from .registry import register


def command(name):
    """Register the decorated function as the command `name`:

        @command("db-migrate")
        def migrate(ctx, args):
            ...
    """

    def decorate(func):
        register(func, name=name)
        return func

    return decorate


def timed(func):
    """With --verbose, say on stderr how long the handler took."""

    def wrapper(ctx, args):
        started = time.perf_counter()
        try:
            return func(ctx, args)
        finally:
            if ctx.verbose:
                ctx.err.write(f"{ctx.command or 'command'} took {time.perf_counter() - started:.3f} s\n")

    return wrapper


def requires_confirmation(func):
    """Refuse to run without --yes (except with --dry-run, which changes nothing anyway)."""

    @functools.wraps(func)
    def guarded(ctx, args):
        if "--yes" not in args and not ctx.dry_run:
            ctx.warn(f"{ctx.command or func.__name__} changes the environment; add --yes to go on")
            return 2
        return func(ctx, [arg for arg in args if arg != "--yes"])

    return guarded
