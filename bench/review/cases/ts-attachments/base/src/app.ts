import type { Route } from "./http.js";
import { showTicket } from "./routes/ticket.js";
import type { TicketStore } from "./tickets.js";

/** The routes, by pattern. The router decodes each `:name` of the path into `params`. */
export function routes(tickets: TicketStore): Record<string, Route> {
  return {
    "GET /tickets/:id": showTicket(tickets),
  };
}
