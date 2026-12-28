import type { Currency, Price, PriceRequest } from "./types.js";

export interface CartLine {
  sku: string;
  quantity: number;
}

export type PriceLookup = (request: PriceRequest) => Promise<Price>;

/** The cart's total in the currency's smallest unit. */
export async function cartTotal(
  tenantId: string,
  currency: Currency,
  lines: CartLine[],
  lookup: PriceLookup,
): Promise<number> {
  const prices = await Promise.all(
    lines.map((line) => lookup({ tenantId, currency, sku: line.sku, quantity: line.quantity })),
  );
  return prices.reduce((sum, price, index) => sum + price.unitAmount * lines[index].quantity, 0);
}
