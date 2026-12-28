import { type Invoice, type InvoiceStore, NotFound, NotOpen } from "./store.js";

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

/** Makes an open invoice void. */
export async function voidInvoice(
  store: InvoiceStore,
  tenantId: string,
  id: string,
): Promise<Invoice> {
  const invoice = await store.find(id);
  if (!invoice) {
    throw new NotFound(`no invoice ${id}`);
  }
  if (invoice.status !== "open") {
    throw new NotOpen(`invoice ${id} is ${invoice.status}`);
  }
  const voided: Invoice = { ...invoice, status: "void" };
  await store.save(voided);
  return voided;
}
