import type { Schedule } from "./schedule.js";
import { instantOf, wallTime } from "./zone.js";

const DAY_MS = 24 * 60 * 60 * 1000;

/** The first time after `after` at which the schedule sends its report. */
export function nextRun(schedule: Schedule, after: Date): Date {
  const { hour, minute, timeZone } = schedule;
  const today = wallTime(after, timeZone);
  if (schedule.every === "day") {
    const candidate = instantOf({ ...today, hour, minute }, timeZone);
    return candidate > after ? candidate : new Date(candidate.getTime() + DAY_MS);
  }
  const day = schedule.day ?? 1;
  const candidate = instantOf({ ...today, day, hour, minute }, timeZone);
  if (candidate > after) {
    return candidate;
  }
  return instantOf({ ...today, month: today.month + 1, day, hour, minute }, timeZone);
}
