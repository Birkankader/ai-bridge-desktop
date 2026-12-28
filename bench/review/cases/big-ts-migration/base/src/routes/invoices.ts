import type { Db, Row } from "../db.js";
import { conflict, FORBIDDEN, NOT_FOUND, type Route } from "../http.js";

function toInvoice(row: Row) {
  return {
    id: row.id,
    number: row.number,
    customerId: row.customer_id,
    totalCents: row.total_cents,
  };
}

export function listInvoices(db: Db): Route {
  return async ({ tenantId, roles, query }) => {
    if (!roles.includes("finance")) {
      return FORBIDDEN;
    }
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, number, customer_id, total_cents FROM invoices WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY number DESC LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toInvoice) };
  };
}

export function showInvoice(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("finance")) {
      return FORBIDDEN;
    }
    const [row] = await db.query(
      "SELECT id, number, customer_id, total_cents FROM invoices WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toInvoice(row) } : NOT_FOUND;
  };
}

export function archiveInvoice(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("finance")) {
      return FORBIDDEN;
    }
    const [found] = await db.query("SELECT id FROM invoices WHERE tenant_id = $1 AND id = $2", [
      tenantId,
      params.id,
    ]);
    if (!found) {
      return NOT_FOUND;
    }
    const rows = await db.query(
      "UPDATE invoices SET archived_at = now() WHERE tenant_id = $1 AND id = $2 AND paid_at IS NULL RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : conflict("A paid invoice stays.");
  };
}
