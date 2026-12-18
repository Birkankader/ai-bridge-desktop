"""status and health: what runs, and whether it is well."""

from ..registry import register
from .inventory import SERVICES


def status(ctx, args):
    """Show the environment and the state of every service."""
    ctx.say(f"environment: {ctx.config.environment}")
    for name in sorted(SERVICES):
        record = SERVICES[name]
        ctx.say(f"{name:<10} {record['state']:<9} {record['replicas']} replicas")


def check_health(ctx, args):
    """Exit 1 when a service is not up."""
    down = [name for name in sorted(SERVICES) if SERVICES[name]["state"] != "up"]
    if down:
        ctx.say("not healthy: " + ", ".join(down))
        return 1
    ctx.say("healthy")
    return 0


register("status", status)
register("health", check_health)
