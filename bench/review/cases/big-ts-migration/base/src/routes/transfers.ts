import type { Db, Row } from "../db.js";
import { conflict, FORBIDDEN, NOT_FOUND, type Route } from "../http.js";

function toTransfer(row: Row) {
  return {
    id: row.id,
    fromAccount: row.from_account,
    toAccount: row.to_account,
    cents: row.cents,
  };
}

export function listTransfers(db: Db): Route {
  return async ({ tenantId, roles, query }) => {
    if (!roles.includes("finance")) {
      return FORBIDDEN;
    }
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, from_account, to_account, cents FROM transfers WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY booked_on DESC LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toTransfer) };
  };
}

export function showTransfer(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("finance")) {
      return FORBIDDEN;
    }
    const [row] = await db.query(
      "SELECT id, from_account, to_account, cents FROM transfers WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toTransfer(row) } : NOT_FOUND;
  };
}

export function archiveTransfer(db: Db): Route {
  return async ({ tenantId, roles, params }) => {
    if (!roles.includes("finance")) {
      return FORBIDDEN;
    }
    const [found] = await db.query("SELECT id FROM transfers WHERE tenant_id = $1 AND id = $2", [
      tenantId,
      params.id,
    ]);
    if (!found) {
      return NOT_FOUND;
    }
    const rows = await db.query(
      "UPDATE transfers SET archived_at = now() WHERE tenant_id = $1 AND id = $2 AND booked_on IS NULL RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : conflict("A booked transfer stays.");
  };
}
