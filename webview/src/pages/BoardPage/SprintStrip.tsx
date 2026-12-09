import type { CSSProperties, ReactNode } from 'react';
import { ArrowPathRoundedSquareIcon } from '@heroicons/react/16/solid';
import { Select } from '@/components/Select';
import { useTranslation } from '@/i18n';
import type { JiraIssuesAnswer, JiraSprint } from '@/shared';
import { ago } from './ReviewMarks';
import { useLedgerView } from '@/hooks/useLedgerView';

const DAY = 24 * 60 * 60 * 1000;

function timeOf(value: unknown): number | null {
  if (typeof value !== 'string') return null;
  const time = Date.parse(value);
  return Number.isNaN(time) ? null : time;
}

/** How much of the sprint's time has gone, from 0 to 1; null when Jira gave no two dates. */
export function sprintElapsed(sprint: JiraSprint, now = Date.now()): number | null {
  const start = timeOf(sprint.startDate);
  const end = timeOf(sprint.endDate);
  if (start === null || end === null || end <= start) return null;
  return Math.max(0, Math.min(1, (now - start) / (end - start)));
}

/** The sprint's days in the user's language ("3 – 17 Nov 2026"), for the title of when it ends. */
export function sprintDates(sprint: JiraSprint, language: string): string | undefined {
  const start = timeOf(sprint.startDate);
  const end = timeOf(sprint.endDate);
  if (end === null) return undefined;
  // `formatRange` is newer than the library types the page is checked against.
  const format: Intl.DateTimeFormat & { formatRange?: (from: number, to: number) => string } = new Intl.DateTimeFormat(language, { dateStyle: 'medium' });
  try {
    return start === null || !format.formatRange ? format.format(end) : format.formatRange(start, end);
  } catch {
    return format.format(end);
  }
}

/**
 * The days of a sprint, the start of each in local time, for the Ledger view's ruler of days: from
 * the day it started to the day it ends. Null when Jira gave no two dates or the sprint is longer
 * than a month, which a ruler of days cannot show.
 */
export function sprintDays(sprint: JiraSprint): number[] | null {
  const start = timeOf(sprint.startDate);
  const end = timeOf(sprint.endDate);
  if (start === null || end === null || end <= start) return null;
  const days: number[] = [];
  const day = new Date(start);
  day.setHours(0, 0, 0, 0);
  while (day.getTime() <= end) {
    if (days.length === 31) return null;
    days.push(day.getTime());
    day.setDate(day.getDate() + 1);
  }
  return days;
}

/** The Ledger view's sprint: its name as a headline, its goal, the days left, and a ruler of its days. */
function LedgerSprint({ sprint, sprints, name, goal, picked, picking, onPick, found }: {
  sprint: JiraSprint;
  sprints: JiraSprint[];
  name: string;
  goal: string;
  picked: string;
  picking: boolean;
  onPick: (sprintId: number) => void;
  found: ReactNode;
}) {
  const { t, i18n } = useTranslation('board');
  const now = Date.now();
  const end = timeOf(sprint.endDate);
  const over = end !== null && end < now;
  const elapsed = sprintElapsed(sprint, now);
  const days = sprintDays(sprint);
  const today = new Date(now);
  today.setHours(0, 0, 0, 0);
  const weekday = new Intl.DateTimeFormat(i18n.language, { weekday: 'short' });
  const endsOn = end === null ? null : new Intl.DateTimeFormat(i18n.language, { day: 'numeric', month: 'short', weekday: 'long' }).format(end);
  return (
    <section aria-label={t('sprint.label')} className="board-sprint board-sprint--ledger mx-4 mb-2.5" data-sprint-strip="sprint" data-sprint={sprint.id}>
      <div className="board-sprint__head">
        {sprints.length > 1 ? (
          <Select
            value={picked}
            options={sprints.map(each => ({ value: String(each.id ?? ''), label: each.name || `#${each.id}` }))}
            onChange={value => { if (value !== picked && value !== '') onPick(Number(value)); }}
            disabled={picking}
            ariaLabel={t('sprint.pick')}
            className="board-sprint__pick board-sprint__name min-w-0"
          />
        ) : <h2 className="board-sprint__name" title={name}>{name}</h2>}
        <p className="board-sprint__goal">{goal && <><b>{t('sprint.goal')}</b><span title={goal}>{goal}</span></>}</p>
        <p className="board-sprint__left" title={sprintDates(sprint, i18n.language)} data-sprint-over={over ? '' : undefined}>
          {end !== null && (
            <b>{over ? t('sprint.ended', { when: ago(end, i18n.language) }) : t('sprint.daysLeft', { count: Math.max(0, Math.ceil((end - now) / DAY)) })}</b>
          )}
          {endsOn && !over && <span>{t('sprint.endsOn', { date: endsOn })}</span>}
          <span>{found}</span>
        </p>
      </div>
      {days && (
        <div className="board-days" aria-hidden="true" style={{ gridTemplateColumns: `repeat(${days.length}, minmax(0, 1fr))` }}>
          {days.map(day => {
            const date = new Date(day);
            const isToday = day === today.getTime();
            return (
              <span key={day} className="board-day" data-weekend={date.getDay() === 0 || date.getDay() === 6 ? '' : undefined}
                data-past={day < today.getTime() ? '' : undefined} data-today={isToday ? '' : undefined}>
                {isToday ? t('sprint.today') : `${weekday.format(date)} ${date.getDate()}`}
              </span>
            );
          })}
          {elapsed !== null && <span className="board-days__lit" style={{ '--lit': elapsed } as CSSProperties} />}
        </div>
      )}
    </section>
  );
}

/**
 * What the board is showing when its issues are the board's own, on one line under the bar. For
 * an active sprint: its name (a picker when the board has several active sprints), its goal, when
 * it ends in words with a small bar of how much of its time has gone, and how many issues it has.
 * For a board with no active sprint: one quiet line that says so. While the issues load, the
 * shapes of the line.
 */
export function SprintStrip({ answer, loading, found, sprintId, picking, onPick }: {
  /** The first page of the issues' answer: it says the source and carries the sprint. */
  answer: JiraIssuesAnswer | undefined;
  loading: boolean;
  /** How many issues came ("12 of 12 issues"). */
  found: ReactNode;
  /** The sprint the user picked before; null means the board's first active one. */
  sprintId: number | null;
  /** A pick is being saved. */
  picking: boolean;
  onPick: (sprintId: number) => void;
}) {
  const { t, i18n } = useTranslation('board');
  const ledger = useLedgerView();
  if (loading || !answer) {
    return (
      <div className="board-sprint mx-4 mb-2.5 flex items-center gap-3" aria-hidden="true" data-sprint-strip="loading">
        <span className="board-skel h-4 w-4" />
        <span className="board-skel h-[11px] w-32" />
        <span className="board-skel h-[9px] w-[34%] max-w-[320px]" />
        <span className="flex-1" />
        <span className="board-skel h-[9px] w-24" />
      </div>
    );
  }
  if (answer.source === 'board') {
    return (
      <section aria-label={t('sprint.label')} className="board-sprint mx-4 mb-2.5 flex flex-wrap items-center gap-x-4 gap-y-1" data-sprint-strip="none">
        <p className="min-w-0 flex-1 basis-[280px] text-label leading-snug text-text-secondary">{t('sprint.none')}</p>
        <span className="board-sprint__fact">{found}</span>
      </section>
    );
  }
  const sprint = answer.sprint;
  if (answer.source !== 'sprint' || !sprint) return null;

  const sprints = answer.sprints ?? [];
  const name = sprint.name || (sprint.id === undefined ? t('sprint.label') : `#${sprint.id}`);
  const end = timeOf(sprint.endDate);
  const over = end !== null && end < Date.now();
  const elapsed = sprintElapsed(sprint);
  const goal = typeof sprint.goal === 'string' ? sprint.goal.trim() : '';
  const picked = String(sprint.id ?? sprintId ?? '');
  if (ledger) {
    return <LedgerSprint sprint={sprint} sprints={sprints} name={name} goal={goal} picked={picked} picking={picking} onPick={onPick} found={found} />;
  }

  return (
    <section aria-label={t('sprint.label')} className="board-sprint mx-4 mb-2.5 flex flex-wrap items-center gap-x-4 gap-y-1.5" data-sprint-strip="sprint" data-sprint={sprint.id}>
      <div className="flex min-w-0 items-center gap-2">
        <span className="board-sprint__mark" aria-hidden="true"><ArrowPathRoundedSquareIcon width={12} height={12} /></span>
        {sprints.length > 1 ? (
          <Select
            value={picked}
            options={sprints.map(each => ({ value: String(each.id ?? ''), label: each.name || `#${each.id}` }))}
            onChange={value => { if (value !== picked && value !== '') onPick(Number(value)); }}
            disabled={picking}
            ariaLabel={t('sprint.pick')}
            className="board-sprint__pick min-w-0 text-body font-semibold text-text-primary"
          />
        ) : (
          <h2 className="min-w-0 truncate text-body font-semibold text-text-primary" title={name}>{name}</h2>
        )}
      </div>
      {goal && (
        <p className="flex min-w-0 flex-1 basis-[220px] items-baseline gap-1.5 text-body text-text-secondary">
          <span className="shrink-0 text-caption text-text-tertiary">{t('sprint.goal')}</span>
          <span className="min-w-0 truncate" title={goal}>{goal}</span>
        </p>
      )}
      {!goal && <span className="flex-1" />}
      {end !== null && (
        <span className="board-sprint__fact inline-flex items-center gap-2" title={sprintDates(sprint, i18n.language)} data-sprint-over={over ? '' : undefined}>
          {elapsed !== null && (
            <span className="board-sprint__time" aria-hidden="true">
              <span style={{ '--elapsed': elapsed } as CSSProperties} />
            </span>
          )}
          <span className="board-sprint__when">{t(over ? 'sprint.ended' : 'sprint.ends', { when: ago(end, i18n.language) })}</span>
        </span>
      )}
      <span className="board-sprint__fact">{found}</span>
    </section>
  );
}
