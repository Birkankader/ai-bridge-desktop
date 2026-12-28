import { resource } from "../resource.js";

export const { list: listProducts, show: showProduct, archive: archiveProduct } = resource({
  table: "products",
  orderBy: "sku",
  fields: {
    sku: "sku",
    title: "title",
    priceCents: "price_cents",
  },
});
