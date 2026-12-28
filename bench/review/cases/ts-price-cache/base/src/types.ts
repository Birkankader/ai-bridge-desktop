export type Currency = "EUR" | "USD" | "TRY";

export interface PriceRequest {
  /** The tenant whose price list applies. Two tenants may sell the same SKU at different prices. */
  tenantId: string;
  sku: string;
  quantity: number;
  currency: Currency;
}

export interface Price {
  sku: string;
  currency: Currency;
  /** Price of one piece in the currency's smallest unit, with the quantity discount taken off. */
  unitAmount: number;
}
