import { resource } from "../resource.js";

export const { list: listCustomers, show: showCustomer, archive: archiveCustomer } = resource({
  table: "customers",
  orderBy: "name",
  fields: {
    name: "name",
    city: "city",
    discount: "discount_percent",
  },
});
