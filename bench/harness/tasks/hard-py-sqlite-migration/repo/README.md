# shopdesk

Customers and orders of a small shop, kept in one SQLite file. Python standard library only.

    python -m shopdesk --db shop.db migrate             # create the database, or bring it up to date
    python -m shopdesk --db shop.db report top          # top customers
    python -m shopdesk --db shop.db report cities       # customers by city
    python -m shopdesk --db shop.db report overdue      # open orders older than 30 days
    python -m shopdesk --db shop.db report duplicates   # customers that look like the same person
    python -m shopdesk --db shop.db export              # customers as CSV
    python -m unittest                                  # the tests

The schema is built by numbered migrations; see [docs/migrations.md](docs/migrations.md).

## API

`shopdesk.db.connect(path)` opens a database: rows are `sqlite3.Row`, foreign keys are on.
`shopdesk.migrate.migrate(conn)` applies the migrations that are missing and returns their
versions.

### Customers: `shopdesk.repository.CustomerRepository(conn)`

| Method | What it does |
|---|---|
| `create(name, email=None, city=None, created_at=None)` | Adds a customer and returns it. The email is trimmed and lower-cased. `created_at` defaults to now (UTC, ISO 8601) |
| `get(customer_id)` | The customer, or `None` |
| `by_email(email)` | The customer with that email (any case), or `None` |
| `all()` | Every customer, by id |
| `rename(customer_id, name)` | Changes the name; `KeyError` for an unknown id |
| `search(text)` | The customers whose display name contains `text`, ignoring case. Whitespace in `text` is collapsed to single spaces and trimmed. Sorted by display name ignoring case, then by id |
| `delete(customer_id)` | Removes the customer and their orders |

A `Customer` has `id`, `full_name` (the name as it was entered), `email`, `city`,
`created_at` and `display_name`.

### Display name

The name as shown everywhere (lists, reports, export): the given names first, then the
family name, separated by single spaces, with no space at either end. Older records came
from the previous system in the form "Family, Given"; they are shown as "Given Family".

| Name as entered | Display name |
|---|---|
| `Anna Schmidt` | `Anna Schmidt` |
| `  Jean   Paul Sartre ` | `Jean Paul Sartre` |
| `Schmidt, Anna` | `Anna Schmidt` |
| `Madonna` | `Madonna` |
| (empty) | (empty) |

### Orders: `shopdesk.repository.OrderRepository(conn)`

`create(customer_id, total_cents, placed_at, status="open")`, `get(order_id)`,
`for_customer(customer_id)` (by date, then id) and `set_status(order_id, status)`. A status is
`open`, `paid` or `cancelled`.

### Reports: `shopdesk.reports`

| Function | Result |
|---|---|
| `top_customers(conn, limit=5)` | `[{"id", "name", "orders", "total_cents"}]`: customers with at least one order that is not cancelled, by the total of those orders, highest first, then by id. `name` is the display name |
| `customers_by_city(conn)` | `{city: [display name, ...]}` for customers with a city: cities in alphabetical order, each city's customers by display name ignoring case, then by id |
| `overdue_orders(conn, today, days=30)` | `[{"order", "customer", "placed_at", "total_cents"}]`: open orders placed more than `days` days before `today`, oldest first, then by order id. `customer` is the display name |
| `duplicate_names(conn)` | `[(name, [ids])]`: display names that more than one customer has, ignoring case, sorted by name ignoring case. The name is written as the customer with the lowest id has it; the ids ascend |

### Export: `shopdesk.export.customers_csv(conn)`

CSV text, `\n` line ends: a header `id,name,email,city,created_at`, then every customer by
id. `name` is the display name; a missing email or city is an empty field.
