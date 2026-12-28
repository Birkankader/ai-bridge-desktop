import { deliveryTime } from "./carrier.js";
import type { Parcel } from "./parcel.js";
import { priceText, shippingCents, weightText } from "./quote.js";

export async function quoteLines(carrierUrl: string, parcel: Parcel): Promise<string[]> {
  const delivery = await deliveryTime(carrierUrl, parcel.country);
  return [
    `Weight: ${weightText(parcel.grams)}`,
    `Shipping: ${priceText(shippingCents(parcel, false))}`,
    delivery ? `Delivery: ${delivery.days} days` : "Delivery: ask us",
  ];
}
