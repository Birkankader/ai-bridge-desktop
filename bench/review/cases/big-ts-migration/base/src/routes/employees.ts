import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toEmployee(row: Row) {
  return {
    id: row.id,
    firstName: row.first_name,
    lastName: row.last_name,
    team: row.team,
  };
}

export function listEmployees(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, first_name, last_name, team FROM employees WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY last_name LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toEmployee) };
  };
}

export function showEmployee(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, first_name, last_name, team FROM employees WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toEmployee(row) } : NOT_FOUND;
  };
}

export function archiveEmployee(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE employees SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
