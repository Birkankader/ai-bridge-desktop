"""A command defined outside opsctl, registered at import.

Run it from the repository's root:

    python -m examples.hello_plugin hello Ada
"""

from opsctl.cli import main
from opsctl.registry import register


def hello(ctx, args):
    """Say hello to someone (the world without a name)."""
    ctx.say("hello " + (args[0] if args else "world"))


register("hello", hello)

if __name__ == "__main__":
    raise SystemExit(main())
