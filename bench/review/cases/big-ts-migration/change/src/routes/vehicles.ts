import { resource } from "../resource.js";

export const { list: listVehicles, show: showVehicle, archive: archiveVehicle } = resource({
  table: "vehicles",
  orderBy: "plate",
  fields: {
    plate: "plate",
    model: "model",
    seats: "seats",
  },
});
