import type { Parcel } from "./parcel.js";

const FREE_FROM_CENTS = 5000;
const PER_KILO_CENTS = 350;

/** What shipping a parcel costs, in cents. */
export function shippingCents(parcel: Parcel, express: boolean): number {
  if (parcel.goodsCents > FREE_FROM_CENTS) {
    return 0;
  }
  return Math.ceil(parcel.grams / 1000) * PER_KILO_CENTS;
}

/** The weight as the quote page shows it. */
export function weightText(grams: number): string {
  return `${Math.round(grams / 1000)} kg`;
}

export function priceText(cents: number): string {
  return cents === 0 ? "free" : `${(cents / 100).toFixed(2)} EUR`;
}
