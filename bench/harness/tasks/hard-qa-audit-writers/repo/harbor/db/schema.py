"""The schema of the warehouse database, created in one go on a new database."""

SCHEMA = """
CREATE TABLE audit_log (
    id INTEGER PRIMARY KEY,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    entity TEXT NOT NULL,
    details TEXT NOT NULL DEFAULT '{}',
    created_at TEXT NOT NULL
);
CREATE INDEX ix_audit_log_entity ON audit_log (entity, id);
CREATE INDEX ix_audit_log_actor ON audit_log (actor, created_at);

CREATE TABLE audit_log_archive (
    id INTEGER PRIMARY KEY,
    actor TEXT NOT NULL,
    action TEXT NOT NULL,
    entity TEXT NOT NULL,
    details TEXT NOT NULL,
    created_at TEXT NOT NULL
);

CREATE TABLE audit_login_attempts (
    id INTEGER PRIMARY KEY,
    username TEXT NOT NULL,
    address TEXT,
    attempted_at TEXT NOT NULL
);

CREATE TABLE users (id INTEGER PRIMARY KEY, username TEXT NOT NULL UNIQUE, display_name TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 1);
CREATE TABLE user_roles (user_id INTEGER NOT NULL REFERENCES users (id), role TEXT NOT NULL, PRIMARY KEY (user_id, role));
CREATE TABLE sessions (token TEXT PRIMARY KEY, user_id INTEGER NOT NULL, device TEXT, started_at TEXT NOT NULL, ended_at TEXT);

CREATE TABLE orders (id INTEGER PRIMARY KEY, number TEXT NOT NULL, status TEXT NOT NULL, total_cents INTEGER NOT NULL, placed_at TEXT NOT NULL, cancelled_at TEXT);
CREATE TABLE pick_lists (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL, status TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE packages (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL, weight_g INTEGER, created_at TEXT NOT NULL);
CREATE TABLE returns (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL, status TEXT NOT NULL, announced_at TEXT NOT NULL, decided_at TEXT);
CREATE TABLE return_lines (return_id INTEGER NOT NULL, sku TEXT NOT NULL, quantity INTEGER NOT NULL);

CREATE TABLE shipments (id INTEGER PRIMARY KEY, order_id INTEGER NOT NULL, carrier TEXT NOT NULL, tracking TEXT, status TEXT NOT NULL, shipped_at TEXT NOT NULL);
CREATE TABLE return_shipments (id INTEGER PRIMARY KEY, return_id INTEGER NOT NULL, carrier TEXT NOT NULL, tracking TEXT, registered_at TEXT NOT NULL);
CREATE TABLE labels (id INTEGER PRIMARY KEY, shipment_id INTEGER NOT NULL, zpl TEXT NOT NULL, reprints INTEGER NOT NULL DEFAULT 0, printed_at TEXT NOT NULL, voided_at TEXT);

CREATE TABLE invoices (id INTEGER PRIMARY KEY, customer_id INTEGER NOT NULL, total_cents INTEGER NOT NULL, status TEXT NOT NULL, issued_on TEXT NOT NULL);
CREATE TABLE invoice_lines (invoice_id INTEGER NOT NULL, description TEXT NOT NULL, amount_cents INTEGER NOT NULL);
CREATE TABLE refunds (id INTEGER PRIMARY KEY, invoice_id INTEGER NOT NULL, amount_cents INTEGER NOT NULL, reason TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE TABLE ledger_entries (id INTEGER PRIMARY KEY, invoice_id INTEGER NOT NULL, amount_cents INTEGER NOT NULL, kind TEXT NOT NULL, created_at TEXT NOT NULL);

CREATE TABLE stock_levels (sku TEXT NOT NULL, location TEXT NOT NULL, quantity INTEGER NOT NULL, PRIMARY KEY (sku, location));
CREATE TABLE adjustments (id INTEGER PRIMARY KEY, sku TEXT NOT NULL, location TEXT NOT NULL, delta INTEGER NOT NULL, reason TEXT NOT NULL, actor TEXT NOT NULL, created_at TEXT NOT NULL);

CREATE TABLE suppliers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, country TEXT, status TEXT NOT NULL, created_at TEXT NOT NULL, approved_at TEXT);
CREATE TABLE supplier_checks (id INTEGER PRIMARY KEY, supplier_id INTEGER NOT NULL, check_name TEXT NOT NULL, passed INTEGER NOT NULL, checked_at TEXT NOT NULL);

CREATE TABLE webhook_subscriptions (id INTEGER PRIMARY KEY, event TEXT NOT NULL, url TEXT NOT NULL, secret TEXT NOT NULL, active INTEGER NOT NULL DEFAULT 1);
CREATE TABLE webhook_failures (id INTEGER PRIMARY KEY, subscription_id INTEGER NOT NULL, event TEXT NOT NULL, status INTEGER, failed_at TEXT NOT NULL);

CREATE TABLE locations (
    id INTEGER PRIMARY KEY,
    aisle TEXT,
    bay INTEGER,
    level INTEGER,
    max_weight_kg INTEGER,
    kind TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE pallets (
    id INTEGER PRIMARY KEY,
    location TEXT,
    sku TEXT,
    quantity INTEGER,
    lot TEXT,
    best_before TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE cycle_counts (
    id INTEGER PRIMARY KEY,
    zone TEXT,
    planned_for TEXT,
    counter TEXT,
    status TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE replenishment_rules (
    id INTEGER PRIMARY KEY,
    sku TEXT,
    location TEXT,
    min_quantity INTEGER,
    max_quantity INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE pick_waves (
    id INTEGER PRIMARY KEY,
    zone TEXT,
    starts_at TEXT,
    picker TEXT,
    priority INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE packing_stations (
    id INTEGER PRIMARY KEY,
    name TEXT,
    printer TEXT,
    scale_id TEXT,
    zone TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE backorders (
    id INTEGER PRIMARY KEY,
    order_id INTEGER,
    sku TEXT,
    quantity INTEGER,
    expected_on TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE order_holds (
    id INTEGER PRIMARY KEY,
    order_id INTEGER,
    reason TEXT,
    placed_by TEXT,
    until TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE carriers (
    id INTEGER PRIMARY KEY,
    name TEXT,
    code TEXT,
    pickup_time TEXT,
    contact_email TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE shipping_rates (
    id INTEGER PRIMARY KEY,
    carrier_code TEXT,
    zone TEXT,
    max_weight_g INTEGER,
    price_cents INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE manifests (
    id INTEGER PRIMARY KEY,
    carrier_code TEXT,
    dock TEXT,
    closes_at TEXT,
    status TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE payments (
    id INTEGER PRIMARY KEY,
    invoice_id INTEGER,
    amount_cents INTEGER,
    method TEXT,
    received_on TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE credit_notes (
    id INTEGER PRIMARY KEY,
    invoice_id INTEGER,
    amount_cents INTEGER,
    reason TEXT,
    issued_on TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE tax_codes (
    id INTEGER PRIMARY KEY,
    code TEXT,
    rate_percent INTEGER,
    country TEXT,
    description TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE role_definitions (
    id INTEGER PRIMARY KEY,
    name TEXT,
    description TEXT,
    can_approve INTEGER,
    max_discount_percent INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE teams (
    id INTEGER PRIMARY KEY,
    name TEXT,
    shift TEXT,
    lead_user_id INTEGER,
    zone TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE user_preferences (
    id INTEGER PRIMARY KEY,
    user_id INTEGER,
    language TEXT,
    scanner_beep INTEGER,
    theme TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE products (
    id INTEGER PRIMARY KEY,
    sku TEXT,
    name TEXT,
    weight_g INTEGER,
    hazard_class TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE categories (
    id INTEGER PRIMARY KEY,
    name TEXT,
    parent_id INTEGER,
    storage_class TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE barcodes (
    id INTEGER PRIMARY KEY,
    sku TEXT,
    code TEXT,
    symbology TEXT,
    units INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE supplier_contacts (
    id INTEGER PRIMARY KEY,
    supplier_id INTEGER,
    name TEXT,
    email TEXT,
    phone TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE purchase_orders (
    id INTEGER PRIMARY KEY,
    supplier_id INTEGER,
    number TEXT,
    expected_on TEXT,
    status TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE docks (
    id INTEGER PRIMARY KEY,
    name TEXT,
    door_width_cm INTEGER,
    kind TEXT,
    zone TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE zones (
    id INTEGER PRIMARY KEY,
    code TEXT,
    temperature_c INTEGER,
    kind TEXT,
    capacity_pallets INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE equipment (
    id INTEGER PRIMARY KEY,
    kind TEXT,
    serial TEXT,
    zone TEXT,
    next_service_on TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE yard_slots (
    id INTEGER PRIMARY KEY,
    code TEXT,
    trailer TEXT,
    carrier_code TEXT,
    arrived_at TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE erp_sync_runs (
    id INTEGER PRIMARY KEY,
    system TEXT,
    direction TEXT,
    started_at TEXT,
    records INTEGER,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);

CREATE TABLE edi_messages (
    id INTEGER PRIMARY KEY,
    partner TEXT,
    message_type TEXT,
    reference TEXT,
    status TEXT,
    active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL
);
"""


def create_schema(conn):
    """Create every table and index on an empty database."""
    conn.executescript(SCHEMA)


def table_names(conn):
    return [row[0] for row in conn.execute("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")]
