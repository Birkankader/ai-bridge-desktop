import { resource } from "../resource.js";

export const { list: listEmployees, show: showEmployee, archive: archiveEmployee } = resource({
  table: "employees",
  orderBy: "last_name",
  fields: {
    firstName: "first_name",
    lastName: "last_name",
    team: "team",
  },
});
