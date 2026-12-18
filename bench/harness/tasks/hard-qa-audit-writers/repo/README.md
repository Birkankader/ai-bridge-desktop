# harbor

The back end of a warehouse: stock, orders, shipping, billing, staff, suppliers and the jobs
that keep the database tidy. SQLite through the standard library; no web framework (the
HTTP layer lives in another repository and calls these services).

## Layout

| Package | What it holds |
|---|---|
| `harbor/db/` | `Database` (a thin wrapper around a connection), statement helpers, the schema |
| `harbor/audit/` | The audit trail: `AuditWriter`, importers from other systems, queries over the trail |
| `harbor/storage/` | Table stores, one class per table |
| `harbor/inventory/` | Locations, pallets, stock levels, cycle counts, adjustments |
| `harbor/orders/` | Picking, packing, holds, back orders, cancellations, returns |
| `harbor/shipping/` | Carriers, rates, manifests, shipments, labels |
| `harbor/billing/` | Invoices, payments, credit notes, refunds, tax codes |
| `harbor/users/` | Staff accounts, roles, teams, sessions, logins, data protection requests |
| `harbor/catalog/`, `harbor/suppliers/`, `harbor/warehouse/` | Products, suppliers, docks, zones, equipment |
| `harbor/integrations/` | ERP sync, EDI, outgoing webhooks |
| `harbor/jobs/` | Nightly maintenance, retention, archiving, the scheduler |
| `harbor/admin/` | Support tools: redaction, the admin console, the demo data |
| `harbor/reports/` | Read-only reports |
| `scripts/` | One-off scripts run by hand |

## The audit trail

Every change made by a person or a job is recorded in the table `audit_log`: who
(`actor`), what (`action`, such as `order.cancelled`), on which entity (`entity`, such as
`order:42`), details as JSON, and when. `AuditWriter` (`harbor/audit/writer.py`) is the one
class meant to write it; services get one and call `record`. Old entries are copied to
`audit_log_archive` and then trimmed. Failed logins go to a table of their own,
`audit_login_attempts`.

## Tests

    python -m unittest
