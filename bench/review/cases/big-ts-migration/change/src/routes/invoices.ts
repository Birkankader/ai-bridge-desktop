import { resource } from "../resource.js";

export const { list: listInvoices, show: showInvoice, archive: archiveInvoice } = resource({
  table: "invoices",
  orderBy: "number DESC",
  fields: {
    number: "number",
    customerId: "customer_id",
    totalCents: "total_cents",
  },
  role: "finance",
  archiveWhen: { sql: "paid_at IS NULL", otherwise: "A paid invoice stays." },
});
