import type { Db, Row } from "../db.js";
import { conflict, NOT_FOUND, type Route } from "../http.js";

function toBooking(row: Row) {
  return {
    id: row.id,
    vehicleId: row.vehicle_id,
    startsAt: row.starts_at,
    endsAt: row.ends_at,
  };
}

export function listBookings(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, vehicle_id, starts_at, ends_at FROM bookings WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY starts_at LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toBooking) };
  };
}

export function showBooking(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, vehicle_id, starts_at, ends_at FROM bookings WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toBooking(row) } : NOT_FOUND;
  };
}

export function archiveBooking(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [found] = await db.query("SELECT id FROM bookings WHERE tenant_id = $1 AND id = $2", [
      tenantId,
      params.id,
    ]);
    if (!found) {
      return NOT_FOUND;
    }
    const rows = await db.query(
      "UPDATE bookings SET archived_at = now() WHERE tenant_id = $1 AND id = $2 AND starts_at > now() RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : conflict("A booking that has begun stays.");
  };
}
