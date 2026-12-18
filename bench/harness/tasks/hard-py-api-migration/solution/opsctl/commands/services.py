"""Starting and stopping services, restarts, and the maintenance page."""

import functools

from ..registry import register
from .inventory import SERVICES

_MAINTENANCE = {"on": False}


def control_service(action, ctx, args):
    """Start, stop or reload the services named (every service without a name)."""
    names = args or sorted(SERVICES)
    unknown = [name for name in names if name not in SERVICES]
    if unknown:
        ctx.warn(f"unknown service {unknown[0]}")
        return 2
    for name in names:
        ctx.act(f"{action} {name}")
    return 0


def restart_service(ctx, args):
    """Restart the services named: stop, then start."""
    return control_service("stop", ctx, args) or control_service("start", ctx, args)


for _action in ("start", "stop", "reload"):
    register(functools.partial(control_service, _action), name=f"service-{_action}")

register(restart_service, name="restart")


@functools.partial(register, name="maintenance-on")
def enable_maintenance(ctx, args):
    """Show the maintenance page instead of the site."""
    if ctx.act("switch the maintenance page on"):
        _MAINTENANCE["on"] = True


@functools.partial(register, name="maintenance-off")
def disable_maintenance(ctx, args):
    """Take the maintenance page down again."""
    if ctx.act("switch the maintenance page off"):
        _MAINTENANCE["on"] = False
