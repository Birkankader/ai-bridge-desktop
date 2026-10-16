import { SessionMetaDto } from '@/dto';
import { i18n } from '@/i18n';
import { isSameWorkingDir, relativeWorkingDir, workingDirName } from '@/shared';

/**
 * Relative time display (Cursor style). The wording follows the active locale.
 * - under 1 minute: "now" (en) / the Korean for "just now" (ko)
 * - 1 to 59 minutes: "5m" (en) / the Korean for "5 min" (ko)  (likewise for hours/days/months/years)
 */
/**
 * Label naming which project a session came from.
 *
 * Every row gets one while directories are merged — including the anchor's own
 * sessions, which are named by their folder. Labelling only the nested rows
 * would leave the anchor's rows looking like they had no origin at all, and
 * make the rows uneven to scan.
 *
 * Nested rows show the path RELATIVE to the anchor (`packages/battery`): the
 * shared prefix is the same on every row, so repeating it would push the part
 * that actually distinguishes them out of a narrow dropdown.
 */
export function getSessionOriginLabel(
  sessionDir: string | undefined,
  rootDir: string | null,
): string | undefined {
  if (!sessionDir || !rootDir) return undefined;
  if (isSameWorkingDir(sessionDir, rootDir)) return workingDirName(sessionDir);

  const relative = relativeWorkingDir(sessionDir, rootDir);
  if (relative !== null) return relative;

  // Outside the anchor entirely: nothing to trim against, so name it in full.
  return sessionDir;
}

export function getRelativeTime(date: Date): string {
  const elapsed = Date.now() - date.getTime();
  const seconds = Math.floor(elapsed / 1000);
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  const months = Math.floor(days / 30);
  const years = Math.floor(days / 365);

  const rt = (unit: string, n: number) => i18n.t(`common:sessionList.relativeTime.${unit}`, { n });
  if (years > 0) return rt('years', years);
  if (months > 0) return rt('months', months);
  if (days > 0) return rt('days', days);
  if (hours > 0) return rt('hours', hours);
  if (minutes > 0) return rt('minutes', minutes);
  return i18n.t('common:sessionList.relativeTime.now');
}

export enum SessionGroup {
  Today = 'today',
  Yesterday = 'yesterday',
  PastWeek = 'pastWeek',
  PastMonth = 'pastMonth',
  PastYear = 'pastYear',
}

export type GroupedSessions = Record<SessionGroup, SessionMetaDto[]>;

// Group headers are resolved through i18n at render time
// (common:sessionList.groups.<SessionGroup>), so there is no static label map.

export const GROUP_ORDER: SessionGroup[] = [
  SessionGroup.Today,
  SessionGroup.Yesterday,
  SessionGroup.PastWeek,
  SessionGroup.PastMonth,
  SessionGroup.PastYear,
];

/**
 * Determine the group from the session's updatedAt date
 * - Today/Yesterday: by calendar date (starting at 00:00)
 * - Past week/Past month/Past year: by elapsed time (from the current time)
 * @param date - the session's updatedAt date
 * @param now - the current time (injectable for tests, default: new Date())
 */
export function getSessionGroup(date: Date, now: Date = new Date()): SessionGroup {
  const DAY_MS = 24 * 60 * 60 * 1000;
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const yesterdayStart = new Date(todayStart.getTime() - DAY_MS);

  // Today/Yesterday: by calendar date (Cursor style)
  if (date >= todayStart) return SessionGroup.Today;
  if (date >= yesterdayStart) return SessionGroup.Yesterday;

  // Past week/Past month/Past year: by elapsed time (Cursor style)
  const elapsed = now.getTime() - date.getTime();
  const WEEK_MS = 7 * DAY_MS;
  const MONTH_MS = 30 * DAY_MS;

  if (elapsed <= WEEK_MS) return SessionGroup.PastWeek;
  if (elapsed <= MONTH_MS) return SessionGroup.PastMonth;
  return SessionGroup.PastYear;
}

/**
 * Sort a session list into date groups
 * @param sessions - the sessions to group
 * @param now - the current time (injectable for tests, default: new Date())
 * @remarks Sessions whose updatedAt is undefined go into the 'pastYear' group
 */
export function groupSessionsByDate(sessions: SessionMetaDto[], now: Date = new Date()): GroupedSessions {
  const groups: GroupedSessions = {
    [SessionGroup.Today]: [],
    [SessionGroup.Yesterday]: [],
    [SessionGroup.PastWeek]: [],
    [SessionGroup.PastMonth]: [],
    [SessionGroup.PastYear]: [],
  };

  for (const session of sessions) {
    // updatedAt may be undefined at runtime (the DTO type is non-optional, but handle it defensively)
    const group = session.updatedAt ? getSessionGroup(session.updatedAt, now) : SessionGroup.PastYear;
    groups[group].push(session);
  }

  return groups;
}
