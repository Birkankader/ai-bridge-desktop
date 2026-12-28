import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toVehicle(row: Row) {
  return {
    id: row.id,
    plate: row.plate,
    model: row.model,
    seats: row.seats,
  };
}

export function listVehicles(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, plate, model, seats FROM vehicles WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY plate LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toVehicle) };
  };
}

export function showVehicle(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, plate, model, seats FROM vehicles WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toVehicle(row) } : NOT_FOUND;
  };
}

export function archiveVehicle(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE vehicles SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
