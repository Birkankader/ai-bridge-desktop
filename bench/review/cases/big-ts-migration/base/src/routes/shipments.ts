import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toShipment(row: Row) {
  return {
    id: row.id,
    orderId: row.order_id,
    sentAt: row.sent_at,
    carrier: row.carrier,
  };
}

export function listShipments(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, order_id, sent_at, carrier FROM shipments WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY sent_at DESC LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toShipment) };
  };
}

export function showShipment(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, order_id, sent_at, carrier FROM shipments WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toShipment(row) } : NOT_FOUND;
  };
}

export function archiveShipment(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE shipments SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
