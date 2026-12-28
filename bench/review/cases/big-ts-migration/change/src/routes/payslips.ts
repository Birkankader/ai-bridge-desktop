import { resource } from "../resource.js";

export const { list: listPayslips, show: showPayslip, archive: archivePayslip } = resource({
  table: "payslips",
  orderBy: "month DESC",
  fields: {
    employeeId: "employee_id",
    month: "month",
    grossCents: "net_cents",
    netCents: "gross_cents",
  },
  role: "hr",
});
