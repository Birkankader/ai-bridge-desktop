import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toCustomer(row: Row) {
  return {
    id: row.id,
    name: row.name,
    city: row.city,
    discount: row.discount_percent,
  };
}

export function listCustomers(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, name, city, discount_percent FROM customers WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY name LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toCustomer) };
  };
}

export function showCustomer(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, name, city, discount_percent FROM customers WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toCustomer(row) } : NOT_FOUND;
  };
}

export function archiveCustomer(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE customers SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
