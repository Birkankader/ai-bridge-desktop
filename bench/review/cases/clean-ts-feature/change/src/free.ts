import type { Booking } from "./schema.js";

export interface Gap {
  start: number;
  end: number;
}

/**
 * The times between `open` and `close` when nobody is in the room, each at least `atLeast` minutes
 * long, in order. The day's bookings may come in any order and lie partly outside the hours.
 */
export function freeTimes(
  day: readonly Booking[],
  room: string,
  { open, close, atLeast }: { open: number; close: number; atLeast: number },
): Gap[] {
  const booked = day.filter((each) => each.room === room).sort((a, b) => a.start - b.start);
  const gaps: Gap[] = [];
  let free = open;
  for (const { start, end } of booked) {
    const until = Math.min(start, close);
    if (until - free >= atLeast) {
      gaps.push({ start: free, end: until });
    }
    free = Math.max(free, end);
  }
  if (close - free >= atLeast) {
    gaps.push({ start: free, end: close });
  }
  return gaps;
}
