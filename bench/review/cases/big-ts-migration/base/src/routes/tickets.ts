import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toTicket(row: Row) {
  return {
    id: row.id,
    subject: row.subject,
    openedAt: row.opened_at,
    assignee: row.assignee_id,
  };
}

export function listTickets(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, subject, opened_at, assignee_id FROM tickets WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY opened_at DESC LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toTicket) };
  };
}

export function showTicket(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, subject, opened_at, assignee_id FROM tickets WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toTicket(row) } : NOT_FOUND;
  };
}

export function archiveTicket(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE tickets SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
