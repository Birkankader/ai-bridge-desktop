import { useState } from 'react';
import { TrophyIcon } from '@heroicons/react/24/outline';
import { Tabs } from '@/components/Tabs';
import { useTranslation } from '@/i18n';
import { formatTokens, type Leaderboard as Board, type LeaderboardPeriod } from './officeTypes';

const PERIODS: readonly LeaderboardPeriod[] = ['day', 'week', 'month'];
const MEDALS = ['#f2c14e', '#c4ccd6', '#d79a63'];

/** `YYYY-MM-DD` as the user's locale writes a day, without moving it to another time zone. */
function dayLabel(date: string, locale: string): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (!match) return date;
  const day = new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, Number(match[3])));
  try {
    return new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'long', timeZone: 'UTC' }).format(day);
  } catch {
    return date;
  }
}

/**
 * The daily token leaderboard as the office server sends it. The server masks it: every row but
 * the user's own comes without a name, and this list never has one to show.
 */
export function Leaderboard({ board, locale }: { board: Board | null; locale: string }) {
  const { t } = useTranslation('office');
  const [period, setPeriod] = useState<LeaderboardPeriod>('day');
  const rows = board?.periods?.[period] ?? [];
  const max = rows.reduce((top, row) => Math.max(top, row.tokens), 0);

  return (
    <section aria-labelledby="office-board-title" className="space-y-3">
      <div className="flex items-center gap-2">
        <TrophyIcon className="h-4 w-4 text-text-tertiary" aria-hidden="true" />
        <h2 id="office-board-title" className="m-0 flex-1 text-sm font-semibold text-text-primary">{t('board.title')}</h2>
      </div>
      {!board ? (
        <p className="text-xs text-text-tertiary">{t('board.waiting')}</p>
      ) : (
        <>
          <Tabs
            look="segmented"
            size="sm"
            fill
            label={t('board.title')}
            value={period}
            onSelect={setPeriod}
            items={PERIODS.map(id => ({ id, label: t(`board.periods.${id}`) }))}
          />
          {rows.length === 0 ? (
            <p className="text-xs text-text-tertiary">{t('board.empty')}</p>
          ) : (
            <ol className="m-0 list-none space-y-1 p-0" aria-label={t(`board.periods.${period}`)}>
              {rows.map((row, index) => {
                const name = row.you ? (row.name ?? t('you')) : t('board.hidden');
                const share = max > 0 ? Math.max(0.04, row.tokens / max) : 0;
                return (
                  <li
                    key={`${row.rank}-${index}`}
                    className={`relative flex items-center gap-2 overflow-hidden rounded-[8px] px-2 py-1.5 text-xs ${row.you ? 'bg-accent-primary-subtle font-semibold text-text-primary' : 'text-text-secondary'}`}
                    aria-current={row.you ? 'true' : undefined}
                  >
                    <span
                      className="absolute inset-y-0 start-0 bg-text-primary/5"
                      style={{ width: `${share * 100}%` }}
                      aria-hidden="true"
                    />
                    <span
                      className="relative flex h-5 w-5 shrink-0 items-center justify-center rounded-full text-2xs font-bold tabular-nums"
                      style={row.rank <= 3 ? { background: MEDALS[row.rank - 1], color: '#3a2c00' } : undefined}
                      aria-label={t('board.rank', { rank: row.rank })}
                    >
                      {row.rank}
                    </span>
                    <span className={`relative min-w-0 flex-1 truncate ${row.you ? '' : 'tracking-[0.2em]'}`} title={row.you ? name : undefined}>
                      {row.you ? name : '***'}
                      {!row.you && <span className="sr-only">{name}</span>}
                    </span>
                    <span className="relative shrink-0 tabular-nums" title={t('board.tokens', { tokens: row.tokens.toLocaleString(locale) })}>
                      {formatTokens(row.tokens, locale)}
                    </span>
                  </li>
                );
              })}
            </ol>
          )}
          <p className="text-caption leading-snug text-text-tertiary">
            {t('board.asOf', { date: dayLabel(board.asOf, locale) })} {t('board.masked')}
          </p>
        </>
      )}
    </section>
  );
}
