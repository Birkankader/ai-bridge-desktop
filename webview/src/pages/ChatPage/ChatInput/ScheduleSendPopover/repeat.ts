/**
 * The "Repeat" part of the schedule send popover: what the user picked, the
 * `repeat` object the core is sent, and whether the choice is complete. Pure, so
 * every rule is a plain unit test. The core works out the first run itself; none
 * of this computes a send time.
 */

import {
  ScheduledRepeatFrequency,
  type ScheduledMessage,
  type ScheduledRepeat,
  type ScheduledRepeatWeekday,
} from '@/shared';

/** "Does not repeat" or one of the frequencies. */
export type RepeatChoice = 'none' | ScheduledRepeatFrequency;

export const REPEAT_CHOICES: RepeatChoice[] = [
  'none',
  ScheduledRepeatFrequency.HOURLY,
  ScheduledRepeatFrequency.DAILY,
  ScheduledRepeatFrequency.WEEKDAYS,
  ScheduledRepeatFrequency.WEEKLY,
];

/** i18n label key (commandPalette namespace) for each choice. */
export const REPEAT_LABEL_KEY: Record<RepeatChoice, string> = {
  none: 'scheduleSend.repeat.none',
  [ScheduledRepeatFrequency.HOURLY]: 'scheduleSend.repeat.hourly',
  [ScheduledRepeatFrequency.DAILY]: 'scheduleSend.repeat.daily',
  [ScheduledRepeatFrequency.WEEKDAYS]: 'scheduleSend.repeat.weekdays',
  [ScheduledRepeatFrequency.WEEKLY]: 'scheduleSend.repeat.weekly',
};

/** Everything the Repeat fields hold; each frequency uses the ones it needs. */
export interface RepeatDraft {
  choice: RepeatChoice;
  /** 0 to 59; hourly. */
  minute: number;
  /** `HH:MM`; daily, weekdays and weekly. */
  time: string;
  /** Weekly. */
  weekday: ScheduledRepeatWeekday;
  timeZone: string;
}

/** The computer's IANA time zone, UTC when the runtime cannot say. */
export function systemTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || 'UTC';
  } catch {
    return 'UTC';
  }
}

/** The time zones the runtime knows, always with the computer's own and UTC among them. */
export function supportedTimeZones(): string[] {
  let zones: string[];
  try {
    const supported = (Intl as unknown as { supportedValuesOf?: (key: string) => string[] })
      .supportedValuesOf;
    zones = supported ? supported('timeZone') : [];
  } catch {
    zones = [];
  }
  const all = new Set(zones);
  all.add('UTC');
  all.add(systemTimeZone());
  return [...all].sort((a, b) => a.localeCompare(b));
}

export function defaultRepeatDraft(): RepeatDraft {
  return {
    choice: 'none',
    minute: 0,
    time: '09:00',
    weekday: 'monday',
    timeZone: systemTimeZone(),
  };
}

/** The draft an edit starts from: the reservation's repeat, or none. */
export function repeatDraftFrom(reservation?: ScheduledMessage): RepeatDraft {
  const draft = defaultRepeatDraft();
  const repeat = reservation?.repeat;
  if (!repeat) return draft;
  return {
    choice: repeat.frequency,
    minute: repeat.minute ?? draft.minute,
    time: repeat.time ?? draft.time,
    weekday: repeat.weekday ?? draft.weekday,
    timeZone: repeat.timeZone || draft.timeZone,
  };
}

const TIME_PATTERN = /^([01]\d|2[0-3]):[0-5]\d$/;

/** Whether the fields the chosen frequency needs are filled in properly. */
export function isRepeatValid(draft: RepeatDraft): boolean {
  if (draft.choice === 'none') return true;
  if (!draft.timeZone) return false;
  if (draft.choice === ScheduledRepeatFrequency.HOURLY) {
    return Number.isInteger(draft.minute) && draft.minute >= 0 && draft.minute <= 59;
  }
  return TIME_PATTERN.test(draft.time);
}

/** The `repeat` object to send, or null for "does not repeat" (or an incomplete choice). */
export function buildRepeat(draft: RepeatDraft): ScheduledRepeat | null {
  if (draft.choice === 'none' || !isRepeatValid(draft)) return null;
  switch (draft.choice) {
    case ScheduledRepeatFrequency.HOURLY:
      return { frequency: draft.choice, minute: draft.minute, timeZone: draft.timeZone };
    case ScheduledRepeatFrequency.WEEKLY:
      return {
        frequency: draft.choice,
        time: draft.time,
        weekday: draft.weekday,
        timeZone: draft.timeZone,
      };
    default:
      return { frequency: draft.choice, time: draft.time, timeZone: draft.timeZone };
  }
}
