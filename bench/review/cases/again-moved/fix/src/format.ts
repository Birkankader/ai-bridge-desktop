/** The numbers of a quote as the page shows them. */

export function weightText(grams: number): string {
  return `${Math.round(grams / 1000)} kg`;
}

export function priceText(cents: number): string {
  return cents === 0 ? "free" : `${(cents / 100).toFixed(2)} EUR`;
}
