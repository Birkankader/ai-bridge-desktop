import { resource } from "../resource.js";

export const { list: listWarehouses, show: showWarehouse, archive: archiveWarehouse } = resource({
  table: "warehouses",
  orderBy: "code",
  fields: {
    code: "code",
    city: "city",
    capacity: "pallet_capacity",
  },
});
