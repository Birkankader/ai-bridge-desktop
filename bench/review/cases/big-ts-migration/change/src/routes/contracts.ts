import { resource } from "../resource.js";

export const { list: listContracts, show: showContract, archive: archiveContract } = resource({
  table: "contracts",
  orderBy: "starts_on",
  fields: {
    employeeId: "employee_id",
    startsOn: "starts_on",
    hours: "weekly_hours",
  },
});
