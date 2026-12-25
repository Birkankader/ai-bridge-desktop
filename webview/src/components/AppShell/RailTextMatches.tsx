import { useEffect, useLayoutEffect, useRef } from 'react';
import { useTranslation } from '@/i18n';
import type { ConversationSearchResult } from '@/shared';
import type { RailContentSearch } from './useRailContentSearch';

interface Props {
  matches: readonly ConversationSearchResult[];
  /** The search still reads: said above what it has found so far. */
  reading: boolean;
  /** Whether more chats say it than these, or the next ones are being looked for. */
  more: RailContentSearch['more'];
  onMore: () => void;
  /** Names the project a chat is in, while the search covers every one. */
  projectOf?: (match: ConversationSearchResult) => string;
  onOpen: (match: ConversationSearchResult) => void;
  /** The list goes away with the focus in it. */
  onLost: () => void;
}

/** So many times in a row the list reads on by itself with nothing to show for it; then it waits to be asked. */
const READS_BY_ITSELF = 3;

/** The chats that say the searched words inside, each with the line that does. */
export function RailTextMatches({ matches, reading, more, onMore, projectOf, onOpen, onLost }: Props) {
  const { t } = useTranslation('shell');
  const list = useRef<HTMLUListElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  // Where the chats that were asked for begin: the keyboard goes on there, not behind them all.
  const goesOnAt = useRef<number | null>(null);
  const readByItself = useRef(0);
  useEffect(() => {
    const at = goesOnAt.current;
    const added = matches.length > (at ?? 0);
    if (added || more === 'none') readByItself.current = 0;
    // Every chat that came is one the rail lists by its title: the user sees none, so it reads on. Not to
    // the end of a long history, though: a common word is in the title of every chat that says it.
    else if (more === 'there' && readByItself.current < READS_BY_ITSELF) {
      readByItself.current += 1;
      onMore();
    }
    if (at === null || (!added && more !== 'none')) return;
    goesOnAt.current = null;
    // The user has gone on somewhere else meanwhile.
    if (document.activeElement !== button.current && document.activeElement !== document.body) return;
    const rows = list.current?.querySelectorAll<HTMLElement>('[data-rail-match]') ?? [];
    rows[Math.min(at, rows.length - 1)]?.focus();
  }, [matches.length, more, onMore]);
  const lost = useRef(onLost);
  lost.current = onLost;
  useLayoutEffect(() => {
    const rows = list.current;
    return () => { if (rows?.contains(document.activeElement)) lost.current(); };
  }, []);
  // The mark is for the matches inside one project: the Ledger view indents them with its chats.
  return (
    <section aria-label={t('rail.inChats')} data-rail-content-search={projectOf ? undefined : ''} className="pt-2">
      <h3 className="px-2.5 pb-1 text-label font-medium text-text-tertiary">{t('rail.inChats')}</h3>
      {reading && <p role="status" className="px-2.5 pb-1 text-body text-text-tertiary">{t('rail.searching')}</p>}
      <ul ref={list} className="flex flex-col gap-0.5">
        {matches.map((match) => (
          <li key={match.sessionId}>
            <button
              type="button"
              data-rail-match={match.sessionId}
              onClick={() => onOpen(match)}
              title={`${match.title} — ${match.snippet}`}
              className="flex w-full flex-col gap-0.5 rounded-[8px] px-2.5 py-1.5 text-start text-title text-text-primary hover:bg-surface-hover focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
            >
              <span className="flex w-full items-baseline gap-2">
                <span className="min-w-0 flex-1 truncate">{match.title}</span>
                {projectOf && <span className="max-w-[45%] shrink-0 truncate text-label text-text-tertiary">{projectOf(match)}</span>}
              </span>
              <span className="w-full truncate text-label text-text-secondary">{match.snippet}</span>
            </button>
          </li>
        ))}
        {more !== 'none' && (
          <li>
            <button
              ref={button}
              type="button"
              aria-disabled={more === 'reading' || undefined}
              // It goes away with the last reading, and one the list started by itself takes the focus along too.
              onFocus={() => { if (more === 'reading') goesOnAt.current ??= matches.length; }}
              onClick={() => {
                if (more === 'reading') return;
                goesOnAt.current = matches.length;
                readByItself.current = 0;
                onMore();
              }}
              className="flex h-[30px] w-full items-center rounded-[8px] px-2.5 text-start text-body text-text-tertiary hover:bg-surface-hover hover:text-text-secondary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
            >
              {t(more === 'reading' ? 'rail.searching' : 'rail.showMore')}
            </button>
          </li>
        )}
      </ul>
    </section>
  );
}
