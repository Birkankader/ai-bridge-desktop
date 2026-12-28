/** A booking as it came in. `parseBooking` is the only way one is made, so what it checked holds. */
export interface Booking {
  room: string;
  /** Minutes since midnight, `start` before `end`, both on the same day. */
  start: number;
  end: number;
  attendees: number;
}

export class InvalidBooking extends Error {}

function minutes(value: unknown, name: string): number {
  if (typeof value !== "number" || !Number.isInteger(value) || value < 0 || value > 24 * 60) {
    throw new InvalidBooking(`${name} must be a whole number of minutes in one day`);
  }
  return value;
}

export function parseBooking(input: unknown): Booking {
  const given = (input ?? {}) as Record<string, unknown>;
  const start = minutes(given.start, "start");
  const end = minutes(given.end, "end");
  if (start >= end) {
    throw new InvalidBooking("start must be before end");
  }
  if (typeof given.room !== "string" || given.room === "") {
    throw new InvalidBooking("room is missing");
  }
  if (typeof given.attendees !== "number" || !Number.isInteger(given.attendees) || given.attendees < 1) {
    throw new InvalidBooking("attendees must be 1 or more");
  }
  return { room: given.room, start, end, attendees: given.attendees };
}
