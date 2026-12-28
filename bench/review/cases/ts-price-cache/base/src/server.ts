import { cartTotal, type CartLine } from "./cart.js";
import { fetchPrice } from "./priceClient.js";
import type { Currency } from "./types.js";

const PRICE_SERVICE = process.env.PRICE_SERVICE_URL ?? "http://localhost:8081";

export async function handleCartTotal(tenantId: string, currency: Currency, lines: CartLine[]) {
  const total = await cartTotal(tenantId, currency, lines, (request) =>
    fetchPrice(PRICE_SERVICE, request),
  );
  return { currency, total };
}
