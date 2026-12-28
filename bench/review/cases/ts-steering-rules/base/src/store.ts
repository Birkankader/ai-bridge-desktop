export interface Invoice {
  id: string;
  /** Whose invoice it is. Ids are counted over all tenants: 1041, 1042, ... */
  tenantId: string;
  amount: number;
  status: "open" | "paid" | "void";
}

export interface InvoiceStore {
  /** The invoice with this id, whichever tenant it belongs to. */
  find(id: string): Promise<Invoice | undefined>;
  save(invoice: Invoice): Promise<void>;
}

export class NotFound extends Error {}
export class NotOpen extends Error {}
