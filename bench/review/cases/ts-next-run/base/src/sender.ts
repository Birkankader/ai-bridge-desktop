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
