import type { PriceLookup } from "./cart.js";
import type { Price, PriceRequest } from "./types.js";

const MAX_AGE_MS = 5 * 60 * 1000;

interface Entry {
  price: Promise<Price>;
  storedAt: number;
}

function cacheKey(request: PriceRequest): string {
  return `${request.sku}:${request.quantity}:${request.currency}`;
}

/**
 * Keeps each price for five minutes. Lookups of the same price that overlap share one request:
 * the promise is stored, not its result.
 */
export function withPriceCache(lookup: PriceLookup, now: () => number = Date.now): PriceLookup {
  const entries = new Map<string, Entry>();
  return (request) => {
    const key = cacheKey(request);
    const known = entries.get(key);
    if (known && now() - known.storedAt < MAX_AGE_MS) {
      return known.price;
    }
    const price = lookup(request);
    entries.set(key, { price, storedAt: now() });
    return price;
  };
}
