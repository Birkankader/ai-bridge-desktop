import type { Db, Row } from "./db.js";
import { type Call, conflict, FORBIDDEN, NOT_FOUND, type Route } from "./http.js";

/** What the three routes of a table need to know. Every text here is code, never input. */
export interface Resource {
  table: string;
  orderBy: string;
  /** The names the API gives, each with its column. `id` is always there. */
  fields: Record<string, string>;
  /** Only callers with this role may use the routes. Without it every signed-in caller may. */
  role?: string;
  /** Which rows may be archived, and what the caller is told about the others. */
  archiveWhen?: { sql: string; otherwise: string };
}

export interface ResourceRoutes {
  list: (db: Db) => Route;
  show: (db: Db) => Route;
  archive: (db: Db) => Route;
}

const DEFAULT_LIMIT = 50;
const MOST = 200;

/** Lists, shows and archives the rows of a table that belong to the caller's tenant. */
export function resource({ table, orderBy, fields, role, archiveWhen }: Resource): ResourceRoutes {
  const columns = ["id", ...Object.values(fields)].join(", ");
  const mine = "tenant_id = $1 AND id = $2";

  const toBody = (row: Row) => {
    const body: Row = { id: row.id };
    for (const [name, column] of Object.entries(fields)) {
      body[name] = row[column];
    }
    return body;
  };
  const guarded =
    (route: Route): Route =>
    async (call: Call) =>
      role !== undefined && !call.roles.includes(role) ? FORBIDDEN : route(call);

  return {
    list: (db) =>
      guarded(async ({ tenantId, query }) => {
        const limit = Math.min(Math.max(Number(query.limit) || DEFAULT_LIMIT, 1), MOST);
        const rows = await db.query(
          `SELECT ${columns} FROM ${table} WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY ${orderBy} LIMIT $2`,
          [tenantId, limit],
        );
        return { status: 200, body: rows.map(toBody) };
      }),

    show: (db) =>
      guarded(async ({ tenantId, params }) => {
        const [row] = await db.query(`SELECT ${columns} FROM ${table} WHERE ${mine}`, [tenantId, params.id]);
        return row ? { status: 200, body: toBody(row) } : NOT_FOUND;
      }),

    archive: (db) =>
      guarded(async ({ tenantId, params }) => {
        const values = [tenantId, params.id];
        const only = archiveWhen ? ` AND ${archiveWhen.sql}` : "";
        const archived = await db.query(
          `UPDATE ${table} SET archived_at = now() WHERE ${mine}${only} RETURNING id`,
          values,
        );
        if (archived.length > 0) {
          return { status: 204 };
        }
        const known = archiveWhen ? await db.query(`SELECT id FROM ${table} WHERE ${mine}`, values) : [];
        return archiveWhen && known.length > 0 ? conflict(archiveWhen.otherwise) : NOT_FOUND;
      }),
  };
}
