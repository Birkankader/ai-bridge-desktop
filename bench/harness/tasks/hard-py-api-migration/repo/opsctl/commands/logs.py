"""logs, logs-search and rotate_logs."""

from ..registry import register as reg
from .inventory import SERVICES


def _service_or_warn(ctx, args):
    if not args or args[0] not in SERVICES:
        ctx.warn(f"name a service: {', '.join(sorted(SERVICES))}")
        return None
    return args[0]


def tail_logs(ctx, args):
    """Show the last lines of a service's log."""
    name = _service_or_warn(ctx, args)
    if name is None:
        return 2
    for line in SERVICES[name]["log"][-10:]:
        ctx.say(f"{name}: {line}")
    return 0


def search_logs(ctx, args):
    """Show the lines of a service's log that hold a word."""
    name = _service_or_warn(ctx, args)
    if name is None:
        return 2
    word = args[1] if len(args) > 1 else ""
    matches = [line for line in SERVICES[name]["log"] if word in line]
    for line in matches:
        ctx.say(f"{name}: {line}")
    return 0 if matches else 1


def rotate_logs(ctx, args):
    """Rotate the logs of every service."""
    for name in sorted(SERVICES):
        ctx.act(f"rotate the log of {name}")


reg("logs", tail_logs)
reg("logs-search", search_logs)
reg("rotate_logs", rotate_logs)
