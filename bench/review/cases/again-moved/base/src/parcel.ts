export interface Parcel {
  /** Whole grams, 1 or more. */
  grams: number;
  /** What the customer paid for the goods, in cents. */
  goodsCents: number;
  country: string;
}
