import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toSupplier(row: Row) {
  return {
    id: row.id,
    name: row.name,
    email: row.contact_email,
    country: row.country,
  };
}

export function listSuppliers(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, name, contact_email, country FROM suppliers WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY name LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toSupplier) };
  };
}

export function showSupplier(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, name, contact_email, country FROM suppliers WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toSupplier(row) } : NOT_FOUND;
  };
}

export function archiveSupplier(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE suppliers SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
