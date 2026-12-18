"""The background workers."""

from .. import registry
from ..decorators import timed
from .inventory import SERVICES


def list_workers(ctx, args):
    """List the worker processes."""
    for index in range(SERVICES["worker"]["replicas"]):
        ctx.say(f"worker-{index}  running")


def drain(ctx, args):
    """Stop giving new jobs to the workers and wait for the running ones."""
    ctx.act("drain the job queue")


registry.register(list_workers, name="workers")
registry.register(timed(drain), name="worker-drain")
