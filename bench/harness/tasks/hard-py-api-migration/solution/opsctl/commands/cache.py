"""The cache commands."""

from ..registry import register

_CACHE = {"keys": 1824, "hits": 98112, "misses": 4310}


def clear_cache(ctx, args):
    """Empty the cache."""
    if ctx.act(f"drop {_CACHE['keys']} keys"):
        _CACHE["keys"] = 0


def cache_stats(ctx, args):
    """Show the size and the hit rate of the cache."""
    lookups = _CACHE["hits"] + _CACHE["misses"]
    rate = 100 * _CACHE["hits"] / lookups if lookups else 0
    ctx.say(f"keys: {_CACHE['keys']}")
    ctx.say(f"hit rate: {rate:.1f}%")


def warm_cache(ctx, args):
    """Fill the cache with the most requested pages."""
    count = int(args[0]) if args else 100
    ctx.act(f"load the {count} most requested pages")


_COMMANDS = (
    ("cache-clear", clear_cache),
    ("cache-stats", cache_stats),
    ("cache-warm", warm_cache),
)

for _name, _handler in _COMMANDS:
    register(_handler, name=_name)
