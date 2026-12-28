import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toWarehouse(row: Row) {
  return {
    id: row.id,
    code: row.code,
    city: row.city,
    capacity: row.pallet_capacity,
  };
}

export function listWarehouses(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, code, city, pallet_capacity FROM warehouses WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY code LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toWarehouse) };
  };
}

export function showWarehouse(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, code, city, pallet_capacity FROM warehouses WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toWarehouse(row) } : NOT_FOUND;
  };
}

export function archiveWarehouse(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE warehouses SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
