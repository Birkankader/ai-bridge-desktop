import type { MailEntry } from './mailTypes';

function startOfDay(ms: number): number {
  const day = new Date(ms);
  return new Date(day.getFullYear(), day.getMonth(), day.getDate()).getTime();
}

/** How many calendar days before the day of [now] the day of [ms] was; summer time cannot shift it. */
function daysBefore(ms: number, now: number): number {
  return Math.round((startOfDay(now) - startOfDay(ms)) / 86_400_000);
}

/** The hour and minute, as the language writes them. */
export function clock(ms: number, language: string): string {
  return new Intl.DateTimeFormat(language, { hour: '2-digit', minute: '2-digit' }).format(ms);
}

/** The name of a day: "Today", "Yesterday", then "Friday, 24 December". */
export function dayName(ms: number, language: string, now = Date.now()): string {
  const before = daysBefore(ms, now);
  const name = before === 0 || before === 1
    ? new Intl.RelativeTimeFormat(language, { numeric: 'auto' }).format(-before, 'day')
    : new Intl.DateTimeFormat(language, { weekday: 'long', day: 'numeric', month: 'long' }).format(ms);
  return name.charAt(0).toLocaleUpperCase(language) + name.slice(1);
}

/** When something was: the clock alone today, the day before it otherwise. */
export function when(ms: number, language: string, now = Date.now()): string {
  return daysBefore(ms, now) === 0 ? clock(ms, language) : `${dayName(ms, language, now)} ${clock(ms, language)}`;
}

export interface MailDay {
  /** The day's start, for a key. */
  day: number;
  mails: MailEntry[];
}

/** [mails] by the day they came, the newest day and mail first. */
export function byDay(mails: MailEntry[]): MailDay[] {
  const days: MailDay[] = [];
  for (const mail of [...mails].sort((a, b) => b.received - a.received)) {
    const day = startOfDay(mail.received);
    const last = days[days.length - 1];
    if (last?.day === day) last.mails.push(mail);
    else days.push({ day, mails: [mail] });
  }
  return days;
}
