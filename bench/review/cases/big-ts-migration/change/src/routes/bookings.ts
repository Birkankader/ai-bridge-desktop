import { resource } from "../resource.js";

export const { list: listBookings, show: showBooking, archive: archiveBooking } = resource({
  table: "bookings",
  orderBy: "starts_at",
  fields: {
    vehicleId: "vehicle_id",
    startsAt: "starts_at",
    endsAt: "ends_at",
  },
  archiveWhen: { sql: "starts_at > now()", otherwise: "A booking that has begun stays." },
});
