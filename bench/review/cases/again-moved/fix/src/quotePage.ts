import { deliveryTime } from "./carrier.js";
import { priceText, weightText } from "./format.js";
import type { Parcel } from "./parcel.js";
import { shippingCents } from "./quote.js";

export async function quoteLines(carrierUrl: string, parcel: Parcel): Promise<string[]> {
  const delivery = await deliveryTime(carrierUrl, parcel.country);
  return [
    `Weight: ${weightText(parcel.grams)}`,
    `Shipping: ${priceText(shippingCents(parcel))}`,
    delivery ? `Delivery: ${delivery.days} days` : "Delivery: ask us",
  ];
}
