"""The migration runner: numbered migrations in migrations/, each applied once, in order.

See docs/migrations.md.
"""

import datetime
import importlib.util
import pathlib
import re
from dataclasses import dataclass

MIGRATIONS_DIR = pathlib.Path(__file__).resolve().parent.parent / "migrations"
FILE_NAME = re.compile(r"^(?P<version>\d{4})_(?P<name>[a-z0-9]+(?:_[a-z0-9]+)*)\.(?P<kind>sql|py)$")


class MigrationError(Exception):
    """A migration is badly named, duplicated or failed."""


@dataclass(frozen=True)
class Migration:
    version: int
    name: str
    path: pathlib.Path

    @property
    def kind(self):
        return self.path.suffix[1:]


def discover(directory=None):
    """The migrations in `directory` (the app's own by default), lowest version first."""
    directory = pathlib.Path(directory or MIGRATIONS_DIR)
    found = {}
    for path in sorted(directory.iterdir()):
        if not path.is_file() or path.name.startswith(("_", ".")) or path.suffix not in (".sql", ".py"):
            continue
        match = FILE_NAME.match(path.name)
        if not match:
            raise MigrationError(f"badly named migration: {path.name}")
        version = int(match["version"])
        if version in found:
            raise MigrationError(f"two migrations have version {version}: {found[version].path.name}, {path.name}")
        found[version] = Migration(version, match["name"], path)
    return [found[version] for version in sorted(found)]


def ensure_table(conn):
    conn.execute(
        "CREATE TABLE IF NOT EXISTS schema_migrations ("
        " version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL)"
    )
    conn.commit()


def applied_versions(conn):
    ensure_table(conn)
    return {row[0] for row in conn.execute("SELECT version FROM schema_migrations")}


def migrate(conn, directory=None, target=None):
    """Apply every migration not applied yet, up to `target` when given; returns their versions."""
    done = applied_versions(conn)
    applied = []
    for migration in discover(directory):
        if target is not None and migration.version > target:
            break
        if migration.version in done:
            continue
        _apply(conn, migration)
        applied.append(migration.version)
    return applied


def _now():
    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")


def _load(migration):
    spec = importlib.util.spec_from_file_location(f"shopdesk_migration_{migration.version:04d}", migration.path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    if not callable(getattr(module, "upgrade", None)):
        raise MigrationError(f"{migration.path.name} has no upgrade(conn)")
    return module


def _apply(conn, migration):
    applied_at = _now()
    try:
        if migration.kind == "sql":
            script = migration.path.read_text(encoding="utf-8")
            # The name matched FILE_NAME and the version is a number, so both are safe to inline.
            conn.executescript(
                f"BEGIN;\n{script}\n;\n"
                f"INSERT INTO schema_migrations (version, name, applied_at)"
                f" VALUES ({migration.version}, '{migration.name}', '{applied_at}');\n"
                "COMMIT;"
            )
        else:
            module = _load(migration)
            conn.execute("BEGIN")
            module.upgrade(conn)
            conn.execute(
                "INSERT INTO schema_migrations (version, name, applied_at) VALUES (?, ?, ?)",
                (migration.version, migration.name, applied_at),
            )
            conn.execute("COMMIT")
    except Exception as error:
        if conn.in_transaction:
            conn.execute("ROLLBACK")
        if isinstance(error, MigrationError):
            raise
        raise MigrationError(f"migration {migration.path.name} failed: {error}") from error
