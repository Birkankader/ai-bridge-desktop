import { describe, it, expect } from 'vitest';
import { ScheduledMessageKind, ScheduledRepeatFrequency } from '@/shared';
import {
  buildRepeat,
  defaultRepeatDraft,
  isRepeatValid,
  repeatDraftFrom,
  supportedTimeZones,
  systemTimeZone,
  type RepeatDraft,
} from '../repeat';

const draft = (change: Partial<RepeatDraft>): RepeatDraft => ({
  ...defaultRepeatDraft(),
  timeZone: 'Europe/Istanbul',
  ...change,
});

describe('systemTimeZone / supportedTimeZones', () => {
  it('the default time zone is the computer\'s', () => {
    expect(defaultRepeatDraft().timeZone).toBe(Intl.DateTimeFormat().resolvedOptions().timeZone);
    expect(systemTimeZone()).toBeTruthy();
  });

  it('the list holds the computer\'s zone and UTC, sorted, with no repeats', () => {
    const zones = supportedTimeZones();
    expect(zones).toContain(systemTimeZone());
    expect(zones).toContain('UTC');
    expect(new Set(zones).size).toBe(zones.length);
    expect(zones).toEqual([...zones].sort((a, b) => a.localeCompare(b)));
  });
});

describe('buildRepeat', () => {
  it('builds nothing for "does not repeat"', () => {
    expect(buildRepeat(draft({ choice: 'none' }))).toBeNull();
  });

  it('hourly carries only the minute', () => {
    expect(buildRepeat(draft({ choice: ScheduledRepeatFrequency.HOURLY, minute: 45 }))).toEqual({
      frequency: 'hourly',
      minute: 45,
      timeZone: 'Europe/Istanbul',
    });
  });

  it('daily and weekdays carry the time', () => {
    expect(buildRepeat(draft({ choice: ScheduledRepeatFrequency.DAILY, time: '07:05' }))).toEqual({
      frequency: 'daily',
      time: '07:05',
      timeZone: 'Europe/Istanbul',
    });
    expect(buildRepeat(draft({ choice: ScheduledRepeatFrequency.WEEKDAYS }))).toEqual({
      frequency: 'weekdays',
      time: '09:00',
      timeZone: 'Europe/Istanbul',
    });
  });

  it('weekly carries the weekday as well', () => {
    expect(
      buildRepeat(draft({ choice: ScheduledRepeatFrequency.WEEKLY, weekday: 'sunday' })),
    ).toEqual({ frequency: 'weekly', time: '09:00', weekday: 'sunday', timeZone: 'Europe/Istanbul' });
  });

  it('builds nothing for an incomplete choice', () => {
    expect(buildRepeat(draft({ choice: ScheduledRepeatFrequency.DAILY, time: '' }))).toBeNull();
  });
});

describe('isRepeatValid', () => {
  it('"does not repeat" is always complete', () => {
    expect(isRepeatValid(draft({ choice: 'none', time: '' }))).toBe(true);
  });

  it('the minute is a whole number from 0 to 59', () => {
    const hourly = ScheduledRepeatFrequency.HOURLY;
    expect(isRepeatValid(draft({ choice: hourly, minute: 0 }))).toBe(true);
    expect(isRepeatValid(draft({ choice: hourly, minute: 59 }))).toBe(true);
    expect(isRepeatValid(draft({ choice: hourly, minute: 60 }))).toBe(false);
    expect(isRepeatValid(draft({ choice: hourly, minute: -1 }))).toBe(false);
    expect(isRepeatValid(draft({ choice: hourly, minute: 1.5 }))).toBe(false);
  });

  it('the time is HH:MM on a 24-hour clock', () => {
    const daily = ScheduledRepeatFrequency.DAILY;
    expect(isRepeatValid(draft({ choice: daily, time: '00:00' }))).toBe(true);
    expect(isRepeatValid(draft({ choice: daily, time: '23:59' }))).toBe(true);
    expect(isRepeatValid(draft({ choice: daily, time: '24:00' }))).toBe(false);
    expect(isRepeatValid(draft({ choice: daily, time: '9:00' }))).toBe(false);
    expect(isRepeatValid(draft({ choice: daily, time: '' }))).toBe(false);
  });

  it('a time zone is needed', () => {
    expect(isRepeatValid(draft({ choice: ScheduledRepeatFrequency.DAILY, timeZone: '' }))).toBe(false);
  });
});

describe('repeatDraftFrom', () => {
  const base = {
    id: 'r1',
    sessionId: 's',
    sendAt: '2031-01-01T00:00:00.000Z',
    message: 'm',
    kind: ScheduledMessageKind.USER_SCHEDULED,
    createdAt: '',
  };

  it('a one-off reservation, or none, starts on "does not repeat"', () => {
    expect(repeatDraftFrom(undefined).choice).toBe('none');
    expect(repeatDraftFrom(base).choice).toBe('none');
  });

  it('a repeating reservation seeds every field it has', () => {
    expect(
      repeatDraftFrom({
        ...base,
        repeat: {
          frequency: ScheduledRepeatFrequency.WEEKLY,
          time: '18:30',
          weekday: 'friday',
          timeZone: 'Asia/Kolkata',
        },
      }),
    ).toEqual({
      choice: 'weekly',
      minute: 0,
      time: '18:30',
      weekday: 'friday',
      timeZone: 'Asia/Kolkata',
    });
  });
});
