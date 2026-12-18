# opsctl

The platform team's operations command line: status, deploys, logs, services, the database, the
cache, users, workers and network checks, in one tool.

    python -m opsctl help
    python -m opsctl status
    python -m opsctl --dry-run deploy 2026.12.1
    python -m opsctl logs api
    python -m opsctl rollback --yes

Options go before the command: `--config FILE` (default `opsctl.ini` in the current folder),
`--dry-run` (say what would change, change nothing) and `--verbose`.

## Adding a command

A command is a function that takes a context and the command's arguments and returns an exit
code (`None` means 0). Register it; its name is the command's unless you give another:

```python
from opsctl.registry import register


def uptime(ctx, args):
    """Show how long each service has been up."""
    ctx.say("api: 12 days")


register(uptime)
```

Put the module in `opsctl/commands/` and import it in `opsctl/commands/__init__.py`. The first
line of the docstring is what `opsctl help` shows.

One handler can serve several names, and a name does not have to match the function's:

```python
register(restart_service, name="restart")
register(restart_service, name="bounce")
```

For a module with many commands, the `command` decorator registers each function as it is
defined:

```python
from opsctl.decorators import command


@command("db-migrate")
def migrate(ctx, args):
    """Apply the pending database migrations."""
```

See [docs/commands.md](docs/commands.md) for the registry and [docs/plugins.md](docs/plugins.md)
for commands that live outside this repository.

## Development

    python -m unittest
