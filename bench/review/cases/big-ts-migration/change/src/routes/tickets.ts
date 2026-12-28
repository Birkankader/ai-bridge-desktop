import { resource } from "../resource.js";

export const { list: listTickets, show: showTicket, archive: archiveTicket } = resource({
  table: "tickets",
  orderBy: "opened_at DESC",
  fields: {
    subject: "subject",
    openedAt: "opened_at",
    assignee: "assignee_id",
  },
});
