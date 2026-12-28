import { expect, test } from "vitest";
import { book } from "./calendar.js";
import { parseBooking } from "./schema.js";

const at = (start: number, end: number, room = "A") =>
  parseBooking({ room, start, end, attendees: 2 });

test("a room is booked once at a time", () => {
  const day = [at(540, 600)];
  expect(book(day, at(570, 630))).toBeNull();
  expect(book(day, at(600, 660))).toHaveLength(2);
  expect(book(day, at(570, 630, "B"))).toHaveLength(2);
});
