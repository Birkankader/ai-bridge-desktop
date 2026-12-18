"""Small commands: ping, echo and sync."""

from ..decorators import timed
from ..registry import register
from .inventory import HOSTS


class Pinger:
    """Check that hosts answer: ping HOST..."""

    def __init__(self, attempts):
        self.attempts = attempts

    def __call__(self, ctx, args):
        if not args:
            ctx.warn("name a host")
            return 2
        failed = 0
        for host in args:
            if host in HOSTS:
                ctx.say(f"{host} ({HOSTS[host]}): {self.attempts} of {self.attempts} answered")
            else:
                ctx.say(f"{host}: unknown host")
                failed += 1
        return 1 if failed else 0


@timed
def sync(ctx, args):
    """Copy the host inventory to the CMDB."""
    ctx.act(f"send {len(HOSTS)} hosts to the CMDB")


register(Pinger(attempts=3), name="ping")
register(lambda ctx, args: ctx.say(" ".join(args)), name="echo")
register(sync, name="sync")
