import { expect, test } from "vitest";
import { freeTimes } from "./free.js";
import { parseBooking } from "./schema.js";

const at = (start: number, end: number, room = "A") =>
  parseBooking({ room, start, end, attendees: 2 });
const hours = { open: 480, close: 1080, atLeast: 30 };

test("an empty day is one gap", () => {
  expect(freeTimes([], "A", hours)).toEqual([{ start: 480, end: 1080 }]);
});

test("the gaps lie between the bookings, whatever order they come in", () => {
  const day = [at(900, 960), at(540, 600), at(540, 1000, "B")];
  expect(freeTimes(day, "A", hours)).toEqual([
    { start: 480, end: 540 },
    { start: 600, end: 900 },
    { start: 960, end: 1080 },
  ]);
});

test("a gap that is too short is left out", () => {
  expect(freeTimes([at(500, 1060)], "A", hours)).toEqual([]);
});

test("bookings outside the hours do not matter", () => {
  const day = [at(400, 500), at(1070, 1200), at(1210, 1300)];
  expect(freeTimes(day, "A", hours)).toEqual([{ start: 500, end: 1070 }]);
});

test("a full day has no gap", () => {
  expect(freeTimes([at(0, 1440)], "A", hours)).toEqual([]);
});
