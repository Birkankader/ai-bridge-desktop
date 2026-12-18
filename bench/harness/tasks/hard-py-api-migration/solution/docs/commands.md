# Commands and the registry

Every command of opsctl is a handler in the registry, `opsctl/registry.py`. The command line looks
the first argument up there and calls the handler with a `Context` and the remaining arguments.

## Handlers

A handler is any callable `handler(ctx, args)`: a function, a bound method, a
`functools.partial`, or an object with `__call__`. It returns the exit code; `None` means 0. It
writes with `ctx.say(...)` and `ctx.warn(...)`, and asks `ctx.act(description)` before changing
anything, so that `--dry-run` works.

## Registering

`register(handler, *, name=None)` adds a command and returns the handler. The name is what users
type, the handler's `__name__` unless `name` gives another:
lower case letters, digits, `-` and `_`, starting with a letter. Registering a name twice raises
`DuplicateCommand`.

```python
from opsctl.registry import register

register(dns_lookup, name="dns")
register(check_port, name="port-check")
```

Names can be built, for families of commands:

```python
import functools

for action in ("start", "stop", "reload"):
    register(functools.partial(control_service, action), name=f"service-{action}")
```

`functools.partial` also turns `register` into a decorator for one name:

```python
@functools.partial(register, name="maintenance-on")
def enable_maintenance(ctx, args):
    """Show the maintenance page instead of the site."""
```

The registry also has:

- `alias(new_name, existing)`: the handler of `existing` under a second name;
- `register_many(pairs)`: `(name, handler)` pairs, in order;
- `lookup(name)`, `unregister(name)`, `commands()`, `names()`;
- `snapshot()` and `restore(saved)`, which tests use to leave the registry as they found it.

## Testing a command

```python
import io
import unittest

from opsctl import registry
from opsctl.context import Context


class UptimeTest(unittest.TestCase):
    def setUp(self):
        self.saved = registry.snapshot()
        registry.register(uptime)

    def tearDown(self):
        registry.restore(self.saved)

    def test_output(self):
        out = io.StringIO()
        registry.lookup("uptime")(Context(out=out), [])
        self.assertIn("api", out.getvalue())
```
