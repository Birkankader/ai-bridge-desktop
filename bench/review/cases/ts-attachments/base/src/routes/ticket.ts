import { NOT_FOUND, type Route } from "../http.js";
import type { TicketStore } from "../tickets.js";

/** GET /tickets/:id. Somebody else's ticket is answered like one that is not there. */
export function showTicket(tickets: TicketStore): Route {
  return async ({ customerId, params }) => {
    const ticket = await tickets.find(params.id);
    if (!ticket || ticket.customerId !== customerId) {
      return NOT_FOUND;
    }
    return { status: 200, body: ticket };
  };
}
