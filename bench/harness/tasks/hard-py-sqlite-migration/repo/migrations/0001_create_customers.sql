-- Customers: one row per person or company that has ordered from the shop.
CREATE TABLE customers (
    id INTEGER PRIMARY KEY,
    full_name TEXT NOT NULL,
    email TEXT UNIQUE,
    created_at TEXT NOT NULL
);
