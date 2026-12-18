"""deploy, rollback and deploy-status."""

from ..decorators import requires_confirmation
from ..registry import register
from .inventory import RELEASES

CURRENT = {"staging": "2026.12.1", "production": "2026.12.0"}


def deploy(ctx, args):
    """Deploy a release to the environment (the newest one without an argument)."""
    release = args[0] if args else RELEASES[-1]
    if release not in RELEASES:
        ctx.warn(f"no release {release}; known: {', '.join(RELEASES)}")
        return 1
    ctx.act(f"deploy {release} to {ctx.config.environment}")
    return 0


@requires_confirmation
def rollback(ctx, args):
    """Go back to the release before the one running (asks for --yes)."""
    running = CURRENT.get(ctx.config.environment, RELEASES[-1])
    index = RELEASES.index(running)
    if index == 0:
        ctx.warn(f"{running} is the oldest release; nothing to go back to")
        return 1
    ctx.act(f"roll {ctx.config.environment} back from {running} to {RELEASES[index - 1]}")
    return 0


def deploy_status(ctx, args):
    """Show the release each environment runs."""
    for environment in sorted(CURRENT):
        ctx.say(f"{environment:<12} {CURRENT[environment]}")


register(name="deploy", handler=deploy)
register(handler=rollback, name="rollback")
register("deploy-status", handler=deploy_status)
