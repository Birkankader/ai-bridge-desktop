CREATE TABLE customers (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL,
    referred_by INTEGER REFERENCES customers (id)
);

CREATE TABLE orders (
    id INTEGER PRIMARY KEY,
    customer_id INTEGER NOT NULL REFERENCES customers (id),
    placed_at TEXT NOT NULL -- UTC, for example 2026-03-31 14:05:00
);

CREATE TABLE order_lines (
    order_id INTEGER NOT NULL REFERENCES orders (id),
    sku TEXT NOT NULL,
    cents INTEGER NOT NULL
);

-- An order may be paid in several parts.
CREATE TABLE payments (
    order_id INTEGER NOT NULL REFERENCES orders (id),
    cents INTEGER NOT NULL
);
