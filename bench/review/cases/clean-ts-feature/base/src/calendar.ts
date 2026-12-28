import type { Booking } from "./schema.js";

/** Whether two bookings of one room are in it at the same time. One may start when the other ends. */
export function overlaps(a: Booking, b: Booking): boolean {
  return a.room === b.room && a.start < b.end && b.start < a.end;
}

/** The day's bookings with one more, or null when its room is taken. */
export function book(day: readonly Booking[], wanted: Booking): Booking[] | null {
  return day.some((booked) => overlaps(booked, wanted)) ? null : [...day, wanted];
}
