"""The database commands: migrations, seed data, backups."""

from ..decorators import command, requires_confirmation

MIGRATIONS = ["0041_orders_index", "0042_customer_email_unique", "0043_drop_legacy_carts"]
APPLIED = MIGRATIONS[:1]


@command("db-migrate")
def migrate(ctx, args):
    """Apply the pending database migrations."""
    pending = [name for name in MIGRATIONS if name not in APPLIED]
    if not pending:
        ctx.say("nothing to migrate")
    for name in pending:
        ctx.act(f"apply {name}")


@command("db-seed")
@requires_confirmation
def seed(ctx, args):
    """Load the seed data into the database (asks for --yes)."""
    ctx.act(f"load the seed data into {ctx.config.environment}")


@command("db-backup")
def backup(ctx, args):
    """Take a backup of the database."""
    label = args[0] if args else "manual"
    ctx.act(f"back up the {ctx.config.environment} database as {label}")


@command("db_status")
def db_status(ctx, args):
    """Show which migrations are applied."""
    for name in MIGRATIONS:
        ctx.say(f"[{'x' if name in APPLIED else ' '}] {name}")
