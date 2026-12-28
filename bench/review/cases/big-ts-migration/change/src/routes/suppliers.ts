import { resource } from "../resource.js";

export const { list: listSuppliers, show: showSupplier, archive: archiveSupplier } = resource({
  table: "suppliers",
  orderBy: "name",
  fields: {
    name: "name",
    email: "contact_email",
    country: "country",
  },
});
