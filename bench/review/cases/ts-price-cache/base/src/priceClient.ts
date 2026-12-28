import type { Price, PriceRequest } from "./types.js";

/** Asks the price service. Rejects when the service cannot be reached or does not answer 200. */
export async function fetchPrice(baseUrl: string, request: PriceRequest): Promise<Price> {
  const url = new URL("/v1/price", baseUrl);
  url.searchParams.set("tenant", request.tenantId);
  url.searchParams.set("sku", request.sku);
  url.searchParams.set("quantity", String(request.quantity));
  url.searchParams.set("currency", request.currency);
  const response = await fetch(url);
  if (!response.ok) {
    throw new Error(`price service answered ${response.status}`);
  }
  return (await response.json()) as Price;
}
