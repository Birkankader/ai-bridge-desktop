/** When a report is sent, as its owner set it. */
export interface Schedule {
  every: "day" | "month";
  hour: number;
  minute: number;
  /** For `month`: 1 to 31. In a shorter month the report is sent on the month's last day. */
  day?: number;
  /** The owner's time zone, such as `Europe/Berlin`. The report comes at this time of theirs all year. */
  timeZone: string;
}
