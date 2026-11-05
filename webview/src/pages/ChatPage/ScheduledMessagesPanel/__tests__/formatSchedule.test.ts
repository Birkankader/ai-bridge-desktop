import { describe, it, expect } from 'vitest';
import { ScheduledRepeatFrequency } from '@/shared';
import { formatAbsolute, formatRepeat, isolateLtr, relativeParts, weekdayName } from '../formatSchedule';

describe('isolateLtr', () => {
  it('wraps a text in a left-to-right isolate and nothing else', () => {
    const wrapped = isolateLtr('2026-07-26 21:05:09');
    expect(wrapped.codePointAt(0)).toBe(0x2066);
    expect(wrapped.codePointAt(wrapped.length - 1)).toBe(0x2069);
    expect(wrapped.slice(1, -1)).toBe('2026-07-26 21:05:09');
  });
});

describe('formatAbsolute', () => {
  it('formats to the second in 24-hour local time', () => {
    // Construct a local Date and round-trip through its ISO string.
    const d = new Date(2026, 6, 26, 21, 5, 9); // 2026-07-26 21:05:09 local
    expect(formatAbsolute(d.toISOString())).toBe('2026-07-26 21:05:09');
  });

  it('zero-pads all fields', () => {
    const d = new Date(2026, 0, 3, 4, 7, 8); // 2026-01-03 04:07:08 local
    expect(formatAbsolute(d.toISOString())).toBe('2026-01-03 04:07:08');
  });

  it('returns the input unchanged when unparseable', () => {
    expect(formatAbsolute('not-a-date')).toBe('not-a-date');
  });
});

describe('relativeParts', () => {
  const now = 1_000_000_000_000; // fixed anchor

  it('picks seconds under a minute', () => {
    expect(relativeParts(now + 45_000, now)).toEqual({ unit: 'second', count: 45 });
  });

  it('picks whole minutes under an hour', () => {
    expect(relativeParts(now + 30 * 60_000, now)).toEqual({ unit: 'minute', count: 30 });
    // 90s → 1 minute (floored)
    expect(relativeParts(now + 90_000, now)).toEqual({ unit: 'minute', count: 1 });
  });

  it('picks whole hours under a day', () => {
    expect(relativeParts(now + 90 * 60_000, now)).toEqual({ unit: 'hour', count: 1 });
    expect(relativeParts(now + 5 * 3_600_000, now)).toEqual({ unit: 'hour', count: 5 });
  });

  it('picks whole days at a day or more', () => {
    expect(relativeParts(now + 25 * 3_600_000, now)).toEqual({ unit: 'day', count: 1 });
    expect(relativeParts(now + 3 * 86_400_000, now)).toEqual({ unit: 'day', count: 3 });
  });

  it('returns "now" for due-or-past times', () => {
    expect(relativeParts(now, now)).toEqual({ unit: 'now', count: 0 });
    expect(relativeParts(now - 5_000, now)).toEqual({ unit: 'now', count: 0 });
  });

  it('returns "now" for an unparseable time', () => {
    expect(relativeParts(NaN, now)).toEqual({ unit: 'now', count: 0 });
  });
});

describe('formatRepeat', () => {
  // A stand-in for i18next's t: the key and its options, so every argument is visible.
  const t = (key: string, options?: Record<string, unknown>) =>
    options ? `${key} ${JSON.stringify(options)}` : key;
  const zone = 'Europe/Istanbul';

  it('hourly names the minute, zero-padded', () => {
    const text = formatRepeat(
      { frequency: ScheduledRepeatFrequency.HOURLY, minute: 5, timeZone: zone },
      t,
    );
    expect(text).toContain('scheduledMessages.repeat.hourly');
    expect(text).toContain('05');
    expect(text).toContain(zone);
  });

  it('daily and weekdays name the time', () => {
    for (const frequency of [ScheduledRepeatFrequency.DAILY, ScheduledRepeatFrequency.WEEKDAYS]) {
      const text = formatRepeat({ frequency, time: '09:00', timeZone: zone }, t);
      expect(text).toContain(`scheduledMessages.repeat.${frequency}`);
      expect(text).toContain('09:00');
      expect(text).toContain(zone);
    }
  });

  it('weekly names the weekday in the given language, and the time', () => {
    const text = formatRepeat(
      { frequency: ScheduledRepeatFrequency.WEEKLY, time: '18:30', weekday: 'friday', timeZone: 'UTC' },
      t,
      'en',
    );
    expect(text).toContain('Friday');
    expect(text).toContain('18:30');
    expect(weekdayName('monday', 'en')).toBe('Monday');
    expect(weekdayName('sunday', 'en')).toBe('Sunday');
    expect(weekdayName('someday', 'en')).toBe('someday');
  });
});
