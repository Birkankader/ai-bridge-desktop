export interface Delivery {
  days: number;
}

/** Asks the carrier how long a delivery to a country takes. The quote page waits for the answer. */
export async function deliveryTime(baseUrl: string, country: string): Promise<Delivery | null> {
  const response = await fetch(`${baseUrl}/delivery/${encodeURIComponent(country)}`);
  if (!response.ok) {
    return null;
  }
  return (await response.json()) as Delivery;
}
