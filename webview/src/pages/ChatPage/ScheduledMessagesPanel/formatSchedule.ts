/**
 * Pure formatters for the scheduled-messages panel. Kept free of React so the
 * relative-time math is unit-testable with a fixed `now`.
 */

import { ScheduledRepeatFrequency, SCHEDULED_REPEAT_WEEKDAYS, type ScheduledRepeat } from '@/shared';

/**
 * Absolute send time, to the SECOND, in 24-hour form (shorter than 12h + AM/PM).
 * `YYYY-MM-DD HH:mm:ss` in local time. Used as the card's precise timestamp.
 */
export function formatAbsolute(iso: string): string {
  const ms = Date.parse(iso);
  if (Number.isNaN(ms)) return iso;
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, '0');
  return (
    `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ` +
    `${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`
  );
}

/**
 * `text` kept as one left-to-right run inside a sentence of a right-to-left language, so a date and a
 * clock inside it are not reordered.
 */
export function isolateLtr(text: string): string {
  return String.fromCharCode(0x2066) + text + String.fromCharCode(0x2069);
}

/** The name of the zone this computer shows times in, or an empty string when it cannot be told. */
export function localTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone ?? '';
  } catch {
    return '';
  }
}

/** The translate function the formatters need (i18next's `t`, or a stand-in in a test). */
type Translate = (key: string, options?: Record<string, unknown>) => string;

/** The weekday's name in `locale`, from a fixed date, so no seven translations are kept. */
export function weekdayName(weekday: string, locale?: string): string {
  const index = SCHEDULED_REPEAT_WEEKDAYS.indexOf(weekday as (typeof SCHEDULED_REPEAT_WEEKDAYS)[number]);
  if (index < 0) return weekday;
  // 2024-01-01 is a Monday.
  return new Intl.DateTimeFormat(locale, { weekday: 'long' }).format(new Date(2024, 0, 1 + index));
}

/**
 * How a repeating message repeats, in words: "Every weekday at 09:00 · Europe/Istanbul".
 * Keys are in the chat namespace under `scheduledMessages.repeat`.
 */
export function formatRepeat(repeat: ScheduledRepeat, t: Translate, locale?: string): string {
  const time = repeat.time ?? '';
  let label: string;
  switch (repeat.frequency) {
    case ScheduledRepeatFrequency.HOURLY:
      label = t('scheduledMessages.repeat.hourly', {
        minute: String(repeat.minute ?? 0).padStart(2, '0'),
      });
      break;
    case ScheduledRepeatFrequency.DAILY:
      label = t('scheduledMessages.repeat.daily', { time });
      break;
    case ScheduledRepeatFrequency.WEEKDAYS:
      label = t('scheduledMessages.repeat.weekdays', { time });
      break;
    case ScheduledRepeatFrequency.WEEKLY:
      label = t('scheduledMessages.repeat.weekly', {
        weekday: weekdayName(repeat.weekday ?? '', locale),
        time,
      });
      break;
    default:
      return repeat.timeZone;
  }
  return t('scheduledMessages.repeat.zone', { label, zone: repeat.timeZone });
}

/** The unit + count for a relative "in N …" label, resolved from ms-until-send. */
export interface RelativeParts {
  /** i18n unit key suffix: 'day' | 'hour' | 'minute' | 'second' | 'now'. */
  unit: 'day' | 'hour' | 'minute' | 'second' | 'now';
  /** The count for the chosen unit (absent for 'now'). */
  count: number;
}

/**
 * Resolve how long until `sendAtMs` from `nowMs` into a coarse unit + count,
 * choosing the largest whole unit that fits (days → hours → minutes → seconds).
 * Non-positive (due or past) → { unit: 'now' } so the UI can say "soon"/"now".
 * `nowMs` is passed in (not read from Date.now()) so this stays pure.
 */
export function relativeParts(sendAtMs: number, nowMs: number): RelativeParts {
  const diff = sendAtMs - nowMs;
  if (Number.isNaN(diff) || diff <= 0) return { unit: 'now', count: 0 };

  const sec = Math.floor(diff / 1000);
  if (sec < 60) return { unit: 'second', count: sec };
  const min = Math.floor(sec / 60);
  if (min < 60) return { unit: 'minute', count: min };
  const hr = Math.floor(min / 60);
  if (hr < 24) return { unit: 'hour', count: hr };
  const day = Math.floor(hr / 24);
  return { unit: 'day', count: day };
}
