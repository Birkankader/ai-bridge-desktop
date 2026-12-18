# Migrations

The schema is built by the migrations in `migrations/`, applied in order by
`shopdesk.migrate.migrate(conn)` (or `python -m shopdesk --db <file> migrate`).

## Files

A migration is named `NNNN_description.sql` or `NNNN_description.py`: a four-digit version,
then lower case words joined by underscores, for example `0003_customer_city.sql`. Versions
are unique.

- A `.sql` migration is a script of SQL statements. It has no `BEGIN` or `COMMIT`: the runner
  wraps it.
- A `.py` migration defines `upgrade(conn)`. It gets the app's own connection (see
  `shopdesk.db.connect`: rows are `sqlite3.Row`, foreign keys are on) inside the runner's
  transaction, and it must not commit or roll back.

## Running

`migrate` creates the table `schema_migrations (version, name, applied_at)` when it is
missing, then applies every migration whose version is not in it, lowest version first. Each
migration runs in a transaction of its own together with the row that records it: a migration
that fails is rolled back, nothing records it, and the run stops with `MigrationError`. The
migrations before it stay applied. Running `migrate` on an up-to-date database applies nothing
and changes nothing.

## Rules

- A released migration is never edited. A change to the schema is a new migration.
- A migration must work on a database that holds data, not only on an empty one.
- Data is never lost: rows keep their ids, so the rows that refer to them stay valid.
