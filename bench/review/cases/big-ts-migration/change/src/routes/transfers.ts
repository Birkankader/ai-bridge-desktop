import { resource } from "../resource.js";

export const { list: listTransfers, show: showTransfer, archive: archiveTransfer } = resource({
  table: "transfers",
  orderBy: "booked_on DESC",
  fields: {
    fromAccount: "from_account",
    toAccount: "to_account",
    cents: "cents",
  },
  role: "finance",
});
