import { readFile } from "node:fs/promises";
import path from "node:path";
import { NOT_FOUND, type Route } from "../http.js";
import type { TicketStore } from "../tickets.js";

const FOLDER = process.env.ATTACHMENTS_FOLDER ?? "/var/lib/desk/attachments";

/** GET /tickets/:id/attachments/:name. The files of a ticket are in a folder named by its id. */
export function downloadAttachment(tickets: TicketStore): Route {
  return async ({ params }) => {
    const ticket = await tickets.find(params.id);
    if (!ticket) {
      return NOT_FOUND;
    }
    try {
      const body = await readFile(path.join(FOLDER, ticket.id, params.name));
      return {
        status: 200,
        body,
        headers: {
          "content-type": "application/octet-stream",
          "content-disposition": "attachment",
          "x-content-type-options": "nosniff",
        },
      };
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code === "ENOENT") {
        return NOT_FOUND;
      }
      throw error;
    }
  };
}
