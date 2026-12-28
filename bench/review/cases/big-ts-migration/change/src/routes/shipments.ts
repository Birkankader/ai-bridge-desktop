import { resource } from "../resource.js";

export const { list: listShipments, show: showShipment, archive: archiveShipment } = resource({
  table: "shipments",
  orderBy: "sent_at DESC",
  fields: {
    orderId: "order_id",
    sentAt: "sent_at",
    carrier: "carrier",
  },
});
