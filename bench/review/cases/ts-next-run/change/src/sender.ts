import { nextRun } from "./nextRun.js";
import type { Schedule } from "./schedule.js";

export interface Report {
  id: string;
  schedule: Schedule;
  /** When it is due next. The sender looks every minute and sends what is due. */
  due: Date;
}

export function dueReports(reports: Report[], now: Date): Report[] {
  return reports.filter((report) => report.due <= now);
}

/** The report after it was sent: due at the next time of its schedule. */
export function sent(report: Report, now: Date): Report {
  return { ...report, due: nextRun(report.schedule, now) };
}
