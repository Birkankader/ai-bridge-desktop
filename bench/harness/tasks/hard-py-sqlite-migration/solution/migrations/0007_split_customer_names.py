"""Split customers.full_name into given_name and family_name (docs/customer-names.md).

full_name is still used by the summary view (0005) and the city index (0006), and SQLite
refuses to drop a column they use, so both are dropped first and made again without it.
The column is dropped in place rather than by copying the table: the runner keeps foreign
keys on, and dropping the old table would delete every order through ON DELETE CASCADE.
"""


def split_name(full_name):
    text = " ".join((full_name or "").split())
    if "," in text:
        family, _, given = text.partition(",")
        return given.strip(), family.strip()
    words = text.split(" ") if text else []
    if not words:
        return "", ""
    if len(words) == 1:
        return words[0], ""
    return " ".join(words[:-1]), words[-1]


def upgrade(conn):
    conn.execute("ALTER TABLE customers ADD COLUMN given_name TEXT NOT NULL DEFAULT ''")
    conn.execute("ALTER TABLE customers ADD COLUMN family_name TEXT NOT NULL DEFAULT ''")
    for row in conn.execute("SELECT id, full_name FROM customers").fetchall():
        given, family = split_name(row["full_name"])
        conn.execute("UPDATE customers SET given_name = ?, family_name = ? WHERE id = ?", (given, family, row["id"]))

    conn.execute("DROP VIEW customer_order_summary")
    conn.execute("DROP INDEX idx_customers_city_name")
    conn.execute("ALTER TABLE customers DROP COLUMN full_name")

    conn.execute("CREATE INDEX idx_customers_family_given ON customers (family_name, given_name)")
    conn.execute("CREATE INDEX idx_customers_city ON customers (city)")
    conn.execute(
        "CREATE VIEW customer_order_summary AS"
        " SELECT c.id AS customer_id, c.given_name AS given_name, c.family_name AS family_name,"
        " c.city AS city, COUNT(o.id) AS order_count, COALESCE(SUM(o.total_cents), 0) AS total_cents"
        " FROM customers c"
        " LEFT JOIN orders o ON o.customer_id = c.id AND o.status != 'cancelled'"
        " GROUP BY c.id"
    )
