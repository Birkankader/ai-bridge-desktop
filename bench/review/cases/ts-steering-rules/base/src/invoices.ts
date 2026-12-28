import { type Invoice, type InvoiceStore, NotFound } from "./store.js";

/** The invoice, when it belongs to the tenant. */
export async function getInvoice(
  store: InvoiceStore,
  tenantId: string,
  id: string,
): Promise<Invoice> {
  const invoice = await store.find(id);
  if (!invoice || invoice.tenantId !== tenantId) {
    throw new NotFound(`no invoice ${id}`);
  }
  return invoice;
}
