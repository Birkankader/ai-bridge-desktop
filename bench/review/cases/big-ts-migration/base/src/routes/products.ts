import type { Db, Row } from "../db.js";
import { NOT_FOUND, type Route } from "../http.js";

function toProduct(row: Row) {
  return {
    id: row.id,
    sku: row.sku,
    title: row.title,
    priceCents: row.price_cents,
  };
}

export function listProducts(db: Db): Route {
  return async ({ tenantId, query }) => {
    const limit = Math.min(Math.max(Number(query.limit) || 50, 1), 200);
    const rows = await db.query(
      "SELECT id, sku, title, price_cents FROM products WHERE tenant_id = $1 AND archived_at IS NULL ORDER BY sku LIMIT $2",
      [tenantId, limit],
    );
    return { status: 200, body: rows.map(toProduct) };
  };
}

export function showProduct(db: Db): Route {
  return async ({ tenantId, params }) => {
    const [row] = await db.query(
      "SELECT id, sku, title, price_cents FROM products WHERE tenant_id = $1 AND id = $2",
      [tenantId, params.id],
    );
    return row ? { status: 200, body: toProduct(row) } : NOT_FOUND;
  };
}

export function archiveProduct(db: Db): Route {
  return async ({ tenantId, params }) => {
    const rows = await db.query(
      "UPDATE products SET archived_at = now() WHERE tenant_id = $1 AND id = $2 RETURNING id",
      [tenantId, params.id],
    );
    return rows.length > 0 ? { status: 204 } : NOT_FOUND;
  };
}
