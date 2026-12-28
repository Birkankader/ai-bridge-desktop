import type { Db, Row } from "../db.js";
import { FORBIDDEN, NOT_FOUND, type Route } from "../http.js";

function toContract(row: Row) {
  return {
    id: row.id,
    employeeId: row.employee_id,
    startsOn: row.starts_on,
    hours: row.weekly_hours,
  };
}

export function listContracts(db: Db): Route {
  return async ({ tenantId, roles, query }) => {
    if (!roles.includes("hr")) {
      return FORBIDDEN;
    }
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, employee_id, starts_on, weekly_hours FROM contracts WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY starts_on LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toContract) };
  };
}

export function showContract(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("hr")) {
      return FORBIDDEN;
    }
    const [row] = await db.query(
      "SELECT id, employee_id, starts_on, weekly_hours FROM contracts WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toContract(row) } : NOT_FOUND;
  };
}

export function archiveContract(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("hr")) {
      return FORBIDDEN;
    }
    const rows = await db.query(
      "UPDATE contracts SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
