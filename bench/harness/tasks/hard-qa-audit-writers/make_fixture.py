"""Writes the routine part of repo/harbor: the everyday services, the reports and the schema.

The hand-written modules (the audit package, the jobs, the admin tools and the services that
touch the trail in unusual ways) are in repo/ already. Every generated service writes its own
table and records changes through AuditWriter, and some read the trail; none writes the trail
another way. Run it from this folder; the output is committed, so the fixture never changes by
accident.
"""

import pathlib
import random

rng = random.Random(20261217)
ROOT = pathlib.Path("repo/harbor")

# path, docstring, class name, entity, table, fields (name, kind), styles
SERVICES = [
    ("inventory/locations.py", "Storage locations: aisle, bay and level, and what each can hold.", "Location", "location", "locations",
     [("aisle", "str"), ("bay", "int"), ("level", "int"), ("max_weight_kg", "int"), ("kind", "str")]),
    ("inventory/pallets.py", "Pallets: where each one stands and what is on it.", "Pallet", "pallet", "pallets",
     [("location", "str"), ("sku", "str"), ("quantity", "int"), ("lot", "str"), ("best_before", "str")]),
    ("inventory/cycle_counts.py", "Cycle counts: counting one zone at a time instead of closing for a full count.", "CycleCount", "cycle_count", "cycle_counts",
     [("zone", "str"), ("planned_for", "str"), ("counter", "str"), ("status", "str")]),
    ("inventory/replenishment.py", "Replenishment rules: when a pick face is refilled from the reserve.", "ReplenishmentRule", "replenishment_rule", "replenishment_rules",
     [("sku", "str"), ("location", "str"), ("min_quantity", "int"), ("max_quantity", "int")]),
    ("orders/picking.py", "Pick waves: the batches of orders a team picks together.", "PickWave", "pick_wave", "pick_waves",
     [("zone", "str"), ("starts_at", "str"), ("picker", "str"), ("priority", "int")]),
    ("orders/packing.py", "Packing stations and their printers and scales.", "PackingStation", "packing_station", "packing_stations",
     [("name", "str"), ("printer", "str"), ("scale_id", "str"), ("zone", "str")]),
    ("orders/backorders.py", "Back orders: lines that could not ship because the stock was not there.", "Backorder", "backorder", "backorders",
     [("order_id", "int"), ("sku", "str"), ("quantity", "int"), ("expected_on", "str")]),
    ("orders/holds.py", "Holds on orders: credit checks, address problems, customer requests.", "OrderHold", "order_hold", "order_holds",
     [("order_id", "int"), ("reason", "str"), ("placed_by", "str"), ("until", "str")]),
    ("shipping/carriers.py", "The carriers we hand parcels to.", "Carrier", "carrier", "carriers",
     [("name", "str"), ("code", "str"), ("pickup_time", "str"), ("contact_email", "str")]),
    ("shipping/rates.py", "What each carrier charges, by zone and weight.", "ShippingRate", "shipping_rate", "shipping_rates",
     [("carrier_code", "str"), ("zone", "str"), ("max_weight_g", "int"), ("price_cents", "int")]),
    ("shipping/manifests.py", "Carrier manifests: the list of parcels a truck takes at one pickup.", "Manifest", "manifest", "manifests",
     [("carrier_code", "str"), ("dock", "str"), ("closes_at", "str"), ("status", "str")]),
    ("billing/payments.py", "Payments received against invoices.", "Payment", "payment", "payments",
     [("invoice_id", "int"), ("amount_cents", "int"), ("method", "str"), ("received_on", "str")]),
    ("billing/credit_notes.py", "Credit notes: money we owe a customer back on an invoice.", "CreditNote", "credit_note", "credit_notes",
     [("invoice_id", "int"), ("amount_cents", "int"), ("reason", "str"), ("issued_on", "str")]),
    ("billing/tax_codes.py", "Tax codes and their rates, by country.", "TaxCode", "tax_code", "tax_codes",
     [("code", "str"), ("rate_percent", "int"), ("country", "str"), ("description", "str")]),
    ("users/roles.py", "Role definitions: what a picker, a lead or a manager may do.", "RoleDefinition", "role_definition", "role_definitions",
     [("name", "str"), ("description", "str"), ("can_approve", "int"), ("max_discount_percent", "int")]),
    ("users/teams.py", "Teams and their shifts.", "Team", "team", "teams",
     [("name", "str"), ("shift", "str"), ("lead_user_id", "int"), ("zone", "str")]),
    ("users/preferences.py", "Personal settings of the staff: language, scanner sounds, theme.", "Preference", "preference", "user_preferences",
     [("user_id", "int"), ("language", "str"), ("scanner_beep", "int"), ("theme", "str")]),
    ("catalog/products.py", "The products we store for our customers.", "Product", "product", "products",
     [("sku", "str"), ("name", "str"), ("weight_g", "int"), ("hazard_class", "str")]),
    ("catalog/categories.py", "Product categories, which decide where a product may be stored.", "Category", "category", "categories",
     [("name", "str"), ("parent_id", "int"), ("storage_class", "str")]),
    ("catalog/barcodes.py", "Barcodes: one product can have several, one per pack size.", "Barcode", "barcode", "barcodes",
     [("sku", "str"), ("code", "str"), ("symbology", "str"), ("units", "int")]),
    ("suppliers/contacts.py", "The people we talk to at each supplier.", "SupplierContact", "supplier_contact", "supplier_contacts",
     [("supplier_id", "int"), ("name", "str"), ("email", "str"), ("phone", "str")]),
    ("suppliers/purchase_orders.py", "Purchase orders: what we expect to receive, and when.", "PurchaseOrder", "purchase_order", "purchase_orders",
     [("supplier_id", "int"), ("number", "str"), ("expected_on", "str"), ("status", "str")]),
    ("warehouse/docks.py", "Loading docks.", "Dock", "dock", "docks",
     [("name", "str"), ("door_width_cm", "int"), ("kind", "str"), ("zone", "str")]),
    ("warehouse/zones.py", "Zones of the building: ambient, chilled, frozen, hazardous.", "Zone", "zone", "zones",
     [("code", "str"), ("temperature_c", "int"), ("kind", "str"), ("capacity_pallets", "int")]),
    ("warehouse/equipment.py", "Forklifts, reach trucks and scanners, and when each is due for service.", "Equipment", "equipment_item", "equipment",
     [("kind", "str"), ("serial", "str"), ("zone", "str"), ("next_service_on", "str")]),
    ("warehouse/yard.py", "The yard: which trailer stands in which slot.", "YardSlot", "yard_slot", "yard_slots",
     [("code", "str"), ("trailer", "str"), ("carrier_code", "str"), ("arrived_at", "str")]),
    ("integrations/erp_sync.py", "Runs of the synchronisation with the customers' ERP systems.", "ErpSyncRun", "erp_sync_run", "erp_sync_runs",
     [("system", "str"), ("direction", "str"), ("started_at", "str"), ("records", "int")]),
    ("integrations/edi.py", "EDI messages exchanged with retail partners.", "EdiMessage", "edi_message", "edi_messages",
     [("partner", "str"), ("message_type", "str"), ("reference", "str"), ("status", "str")]),
]

RETIRE_VERBS = [("retire", "retired"), ("archive", "archived"), ("close", "closed"), ("disable", "disabled")]

PACKAGES = {
    "inventory": "Stock: locations, pallets, counts, replenishment and adjustments.",
    "orders": "Orders on their way through the building: picking, packing, holds, cancellations, returns.",
    "shipping": "Carriers, rates, manifests, shipments and labels.",
    "billing": "Invoices, payments, credit notes, refunds and tax codes.",
    "users": "Staff: accounts, roles, teams, sessions, logins and data protection requests.",
    "catalog": "Products, categories and barcodes.",
    "suppliers": "Suppliers, their contacts and purchase orders.",
    "warehouse": "The building: zones, docks, the yard and the equipment.",
    "integrations": "Talking to other systems: ERP, EDI and webhooks.",
    "reports": "Read-only reports for the office.",
}


def words(name):
    return name.replace("_", " ")


def validation(fields):
    out = []
    for name, kind in fields:
        if kind == "int" and rng.random() < 0.5:
            out.append(f"        if {name} < 0:")
            out.append(f'            raise ValueError("{words(name)} cannot be negative")')
        elif kind == "str" and rng.random() < 0.4:
            out.append(f"        if not {name}:")
            out.append(f'            raise ValueError("a {words(name)} is required")')
    return out


def service_class(spec):
    path, doc, cls, entity, table, fields = spec
    noun = words(entity)
    params = ", ".join(name for name, _ in fields)
    changeable = rng.sample(fields, k=min(len(fields), rng.choice([2, 3])))
    retire, retired = rng.choice(RETIRE_VERBS)
    order_field = fields[0][0]
    raw_insert = rng.random() < 0.35
    lines = [
        f'"""{doc}"""',
        "",
        "import datetime",
        "",
        "from harbor.audit.queries import history",
        "from harbor.db.helpers import insert_row, select_rows, update_rows",
        "",
        f'TABLE = "{table}"',
        "",
        "",
        "def _now():",
        '    return datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds")',
        "",
        "",
        f"class {cls}Service:",
        f'    """Adds, changes and {retires(retire)} {words(table)}; every change is recorded in the audit trail."""',
        "",
        "    def __init__(self, db, audit):",
        "        self.db = db",
        "        self.audit = audit",
        "",
        f"    def create(self, actor, {params}):",
        f'        """Add a {noun}; returns its id."""',
        *validation(fields),
    ]
    if raw_insert:
        columns = ", ".join([name for name, _ in fields] + ["active", "created_at"])
        marks = ", ".join(["?"] * len(fields) + ["1", "?"])
        lines += [
            "        cursor = self.db.conn.execute(",
            f'            "INSERT INTO {table} ({columns}) "',
            f'            "VALUES ({marks})",',
            f"            ({params}, _now()),",
            "        )",
            "        new_id = cursor.lastrowid",
        ]
    else:
        lines += ["        new_id = insert_row(self.db.conn, TABLE, {"]
        lines += [f'            "{name}": {name},' for name, _ in fields]
        lines += ['            "active": 1,', '            "created_at": _now(),', "        })"]
    first = fields[0][0]
    lines += [
        f'        self.audit.record(actor, "{entity}.created", f"{entity}:{{new_id}}", {{"{first}": {first}}})',
        "        return new_id",
        "",
        f"    def get(self, {entity}_id):",
        f'        rows = select_rows(self.db.conn, TABLE, "id = ?", ({entity}_id,))',
        "        return rows[0] if rows else None",
    ]
    for name, kind in changeable:
        lines += [
            "",
            f"    def set_{name}(self, actor, {entity}_id, value):",
            f'        """Change the {words(name)} of a {noun}; returns False when it already had that value."""',
            f"        current = self.get({entity}_id)",
            "        if current is None:",
            f"            raise KeyError({entity}_id)",
            f'        if current["{name}"] == value:',
            "            return False",
            f'        update_rows(self.db.conn, TABLE, {{"{name}": value}}, "id = ?", ({entity}_id,))',
            f'        self.audit.record(actor, "{entity}.{name}_changed", f"{entity}:{{{entity}_id}}",',
            f'                          {{"from": current["{name}"], "to": value}})',
            "        return True",
        ]
    lines += [
        "",
        f"    def {retire}(self, actor, {entity}_id, reason):",
        f'        """Take a {noun} out of use; it stays in the table for the history."""',
        f'        changed = self.db.run(f"UPDATE {{TABLE}} SET active = 0 WHERE id = ? AND active = 1", ({entity}_id,))',
        "        if changed:",
        f'            self.audit.record(actor, "{entity}.{retired}", f"{entity}:{{{entity}_id}}", {{"reason": reason}})',
        "        return bool(changed)",
        "",
        "    def list_active(self, limit=200):",
        f'        return select_rows(self.db.conn, TABLE, "active = 1", order_by="{order_field}, id", limit=limit)',
        "",
        f"    def history(self, {entity}_id):",
        f'        """The audit entries about one {noun}, oldest first."""',
        f'        return history(self.db, f"{entity}:{{{entity}_id}}")',
    ]
    if rng.random() < 0.5:
        lines += [
            "",
            "    def import_many(self, actor, rows):",
            f'        """Add many {words(table)} at once, from dicts of column values; returns their ids."""',
            "        ids = []",
            "        with self.db.transaction():",
            "            for row in rows:",
            '                ids.append(insert_row(self.db.conn, TABLE, {**row, "active": 1, "created_at": _now()}))',
            f'            self.audit.record_many((actor, "{entity}.created", f"{entity}:{{new_id}}", {{"bulk": True}}) for new_id in ids)',
            "        return ids",
        ]
    if rng.random() < 0.5:
        lines += [
            "",
            f"    def last_changed_by(self, {entity}_id):",
            f'        """Who changed this {noun} last, and when, read from the audit trail."""',
            "        row = self.db.query_one(",
            '            "SELECT actor, created_at FROM audit_log WHERE entity = ? ORDER BY id DESC LIMIT 1",',
            f'            (f"{entity}:{{{entity}_id}}",),',
            "        )",
            "        return dict(row) if row else None",
        ]
    find_field = rng.choice(fields)[0]
    lines += [
        "",
        "",
        f"def count_{table}(db, active_only=True):",
        '    where = "active = 1" if active_only else "1"',
        '    return db.query_one(f"SELECT COUNT(*) FROM {TABLE} WHERE {where}")[0]',
        "",
        "",
        f"def find_by_{find_field}(db, value):",
        f'    return db.query(f"SELECT * FROM {{TABLE}} WHERE {find_field} = ? ORDER BY id", (value,))',
    ]
    if rng.random() < 0.4:
        lines += [
            "",
            "",
            "def changes_today(db):",
            f'    """How many audit entries about {words(table)} were written today."""',
            "    return db.query_one(",
            f'        "SELECT COUNT(*) FROM audit_log WHERE entity LIKE ? AND created_at >= date(\'now\')", ("{entity}:%",)',
            "    )[0]",
        ]
    return "\n".join(lines) + "\n"


def retires(verb):
    return {"retire": "retires", "archive": "archives", "close": "closes", "disable": "disables"}[verb]


REPORTS = {
    "reports/throughput.py": '''"""Throughput: orders picked, packed and shipped per day."""


def shipped_per_day(db, since):
    rows = db.query(
        "SELECT substr(shipped_at, 1, 10) AS day, COUNT(*) AS n FROM shipments WHERE shipped_at >= ? "
        "GROUP BY day ORDER BY day",
        (since,),
    )
    return {row["day"]: row["n"] for row in rows}


def picks_per_wave(db, since):
    rows = db.query(
        "SELECT w.id, w.zone, COUNT(p.id) AS picks FROM pick_waves w "
        "LEFT JOIN pick_lists p ON p.created_at >= w.starts_at WHERE w.starts_at >= ? "
        "GROUP BY w.id ORDER BY w.starts_at",
        (since,),
    )
    return [dict(row) for row in rows]


def cancelled_share(db, since):
    """The share of orders placed since `since` that were cancelled, from 0 to 1."""
    row = db.query_one(
        "SELECT COUNT(*), SUM(status = 'cancelled') FROM orders WHERE placed_at >= ?", (since,)
    )
    total, cancelled = row[0], row[1] or 0
    return cancelled / total if total else 0.0
''',
    "reports/occupancy.py": '''"""Occupancy: how full each zone and location is."""


def pallets_per_zone(db):
    rows = db.query(
        "SELECT z.code, z.capacity_pallets, COUNT(p.id) AS pallets FROM zones z "
        "LEFT JOIN locations l ON l.aisle LIKE z.code || '%' "
        "LEFT JOIN pallets p ON p.location = l.aisle || '-' || l.bay || '-' || l.level AND p.active = 1 "
        "WHERE z.active = 1 GROUP BY z.code ORDER BY z.code"
    )
    return [
        {"zone": row["code"], "pallets": row["pallets"], "capacity": row["capacity_pallets"],
         "share": row["pallets"] / row["capacity_pallets"] if row["capacity_pallets"] else None}
        for row in rows
    ]


def empty_locations(db, kind=None):
    sql = "SELECT * FROM locations l WHERE l.active = 1 AND NOT EXISTS (SELECT 1 FROM pallets p WHERE p.location = l.aisle || '-' || l.bay || '-' || l.level AND p.active = 1)"
    params = ()
    if kind is not None:
        sql += " AND l.kind = ?"
        params = (kind,)
    return db.query(sql + " ORDER BY l.aisle, l.bay, l.level", params)
''',
    "reports/staff_activity.py": '''"""What the staff did, read from the audit trail. Nothing here writes it."""

from harbor.audit.constants import AUDIT_TABLE


def actions_per_person(db, since):
    rows = db.query(
        f"SELECT actor, COUNT(*) AS n FROM {AUDIT_TABLE} WHERE created_at >= ? AND actor != 'system' "
        "GROUP BY actor ORDER BY n DESC, actor",
        (since,),
    )
    return [(row["actor"], row["n"]) for row in rows]


def busiest_hours(db, since):
    rows = db.query(
        "SELECT substr(created_at, 12, 2) AS hour, COUNT(*) AS n FROM audit_log "
        "WHERE created_at >= ? GROUP BY hour ORDER BY hour",
        (since,),
    )
    return {int(row["hour"]): row["n"] for row in rows}


def forced_logouts(db, since):
    """Sessions ended by a lead rather than by their owner."""
    return db.query(
        "SELECT actor, entity, details, created_at FROM audit_log "
        "WHERE action = 'session.forced_logout' AND created_at >= ? ORDER BY id",
        (since,),
    )


def archived_actions(db, actor):
    """The entries of `actor` that were already moved to the archive."""
    return db.query("SELECT * FROM audit_log_archive WHERE actor = ? ORDER BY id", (str(actor),))
''',
    "reports/exceptions.py": '''"""Exceptions the office follows up every morning."""

import datetime


def _days_ago(days):
    return (datetime.date.today() - datetime.timedelta(days=days)).isoformat()


def lost_shipments(db, days=14):
    return db.query(
        "SELECT * FROM shipments WHERE status = 'lost' AND shipped_at >= ? ORDER BY shipped_at", (_days_ago(days),)
    )


def long_holds(db, days=3):
    return db.query(
        "SELECT * FROM order_holds WHERE active = 1 AND created_at < ? ORDER BY created_at", (_days_ago(days),)
    )


def reprinted_labels(db, threshold=2):
    """Labels printed more than `threshold` extra times: usually a printer that needs a look."""
    return db.query("SELECT * FROM labels WHERE reprints > ? ORDER BY reprints DESC, id", (threshold,))


def failed_webhooks(db, days=1):
    return db.query(
        "SELECT subscription_id, event, COUNT(*) AS n FROM webhook_failures WHERE failed_at >= ? "
        "GROUP BY subscription_id, event ORDER BY n DESC",
        (_days_ago(days),),
    )
''',
}

CORE_TABLES = """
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
"""


def schema():
    tables = []
    for _, _, _, _, table, fields in SERVICES:
        columns = ["    id INTEGER PRIMARY KEY"]
        columns += [f"    {name} {'INTEGER' if kind == 'int' else 'TEXT'}" for name, kind in fields]
        columns += ["    active INTEGER NOT NULL DEFAULT 1", "    created_at TEXT NOT NULL"]
        tables.append(f"CREATE TABLE {table} (\n" + ",\n".join(columns) + "\n);")
    body = CORE_TABLES.strip() + "\n\n" + "\n\n".join(tables)
    return (
        '"""The schema of the warehouse database, created in one go on a new database."""\n\n'
        f'SCHEMA = """\n{body}\n"""\n\n\n'
        "def create_schema(conn):\n"
        '    """Create every table and index on an empty database."""\n'
        "    conn.executescript(SCHEMA)\n\n\n"
        "def table_names(conn):\n"
        "    return [row[0] for row in conn.execute(\"SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name\")]\n"
    )


def main():
    for package, doc in PACKAGES.items():
        (ROOT / package).mkdir(parents=True, exist_ok=True)
        (ROOT / package / "__init__.py").write_text(f'"""{doc}"""\n', encoding="utf-8", newline="\n")
    for spec in SERVICES:
        (ROOT / spec[0]).write_text(service_class(spec), encoding="utf-8", newline="\n")
    for path, text in REPORTS.items():
        (ROOT / path).write_text(text, encoding="utf-8", newline="\n")
    (ROOT / "db/schema.py").write_text(schema(), encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
