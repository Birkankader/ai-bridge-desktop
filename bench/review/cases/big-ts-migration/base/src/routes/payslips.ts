import type { Db, Row } from "../db.js";
import { FORBIDDEN, NOT_FOUND, type Route } from "../http.js";

function toPayslip(row: Row) {
  return {
    id: row.id,
    employeeId: row.employee_id,
    month: row.month,
    grossCents: row.gross_cents,
    netCents: row.net_cents,
  };
}

export function listPayslips(db: Db): Route {
  return async ({ tenantId, roles, query }) => {
    if (!roles.includes("hr")) {
      return FORBIDDEN;
    }
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, employee_id, month, gross_cents, net_cents FROM payslips WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY month DESC LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toPayslip) };
  };
}

export function showPayslip(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("hr")) {
      return FORBIDDEN;
    }
    const [row] = await db.query(
      "SELECT id, employee_id, month, gross_cents, net_cents FROM payslips WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toPayslip(row) } : NOT_FOUND;
  };
}

export function archivePayslip(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("hr")) {
      return FORBIDDEN;
    }
    const rows = await db.query(
      "UPDATE payslips SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
