import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toNote(row: Row) {
  return {
    id: row.id,
    text: row.body,
    authorId: row.author_id,
  };
}

export function listNotes(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, body, author_id FROM notes WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY id DESC LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toNote) };
  };
}

export function showNote(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, body, author_id FROM notes WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toNote(row) } : NOT_FOUND;
  };
}

export function archiveNote(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE notes SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
