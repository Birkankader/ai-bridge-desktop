/** What a clock on the wall shows. Months start at 1. */
export interface WallTime {
  year: number;
  month: number;
  day: number;
  hour: number;
  minute: number;
}

/** What a clock in the zone shows at an instant. */
export function wallTime(at: Date, timeZone: string): WallTime {
  const parts = new Intl.DateTimeFormat("en-US", {
    timeZone, hourCycle: "h23", year: "numeric", month: "numeric", day: "numeric", hour: "numeric", minute: "numeric",
  }).formatToParts(at);
  const read = (type: string) => Number(parts.find((part) => part.type === type)?.value);
  return { year: read("year"), month: read("month"), day: read("day"), hour: read("hour"), minute: read("minute") };
}

function asUtc(time: WallTime): number {
  return Date.UTC(time.year, time.month - 1, time.day, time.hour, time.minute);
}

/**
 * The instant at which a clock in the zone shows this. A number past its end carries over, as in
 * `Date.UTC`: day 32 of January is the 1st of February.
 */
export function instantOf(time: WallTime, timeZone: string): Date {
  const wanted = asUtc(time);
  let at = wanted;
  // The first step may land on the other side of a clock change; the second settles it.
  for (let step = 0; step < 2; step += 1) {
    at += wanted - asUtc(wallTime(new Date(at), timeZone));
  }
  return new Date(at);
}
