import { useNavigate } from 'react-router-dom';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { useTranslation } from '@/i18n';
import { useLedgerView } from '@/hooks/useLedgerView';
import { sessionToPath, withWorkingDir, withWorkspace } from '@/router/routes';
import type { RailSessionStatus } from './RailSessionRow';
import { RailStatusMark } from './RailStatusMark';
import type { PinPlace, SessionMarks } from './useSessionMarks';

/** The last part of a folder path: the name a project is known by when nothing else names it. */
function folderName(path: string): string {
  return path.replace(/[\\/]+$/, '').split(/[\\/]/).pop() || path;
}

/**
 * The pinned chats whose place is known, in pinning order, narrowed by the rail's search and by
 * [shows]: the rail's mode, so a chat pinned on the Chat side is not listed on the Code side and
 * the other way round.
 */
export function pinnedRows(
  marks: SessionMarks,
  query: string,
  shows: (place: PinPlace) => boolean = () => true,
): Array<{ id: string; place: PinPlace }> {
  const wanted = query.trim().toLocaleLowerCase();
  const rows: Array<{ id: string; place: PinPlace }> = [];
  for (const id of marks.pinned) {
    const place = marks.places?.get(id);
    if (!place || !shows(place)) continue;
    if (wanted && !(place.title ?? '').toLocaleLowerCase().includes(wanted)) continue;
    rows.push({ id, place });
  }
  return rows;
}

/**
 * The pinned chats of every environment of the rail's mode, together at the top of the rail,
 * above the environments. A click opens the chat where it lives: the window moves to that folder, as it
 * does for a chat of another environment. A chat pinned by an older release appears here once its
 * environment has been opened, which is when the rail learns where it is.
 */
export function RailPinnedChats({ marks, query, shows, currentSessionId, statusOf, onNavigate }: {
  marks: SessionMarks;
  query: string;
  /** Whether a pinned chat belongs to the rail's mode (Chat or Code). */
  shows?: (place: PinPlace) => boolean;
  currentSessionId: string | null;
  statusOf: (sessionId: string) => RailSessionStatus;
  onNavigate: () => void;
}) {
  const { t } = useTranslation('shell');
  const navigate = useNavigate();
  const ledger = useLedgerView();
  const rows = pinnedRows(marks, query, shows);
  if (rows.length === 0) return null;

  const open = (id: string, place: PinPlace) => {
    navigate(withWorkspace(withWorkingDir(sessionToPath(id), place.workingDir), place.workspace ?? null));
    onNavigate();
  };

  return (
    <section aria-label={t('rail.pinned')} data-rail-pinned-group className="shrink-0">
      <h2 className="mt-2 flex h-[32px] items-center ps-2.5 text-label font-medium text-text-tertiary">{ledger ? t('rail.pinnedChats') : t('rail.pinned')}</h2>
      <ul className="flex flex-col gap-0.5">
        {rows.map(({ id, place }) => {
          const status = statusOf(id);
          const current = id === currentSessionId;
          return (
            <li key={id} className={`group flex h-[32px] items-center rounded-[8px] ${current ? 'bg-surface-pressed' : 'hover:bg-surface-hover'}`}>
              <button
                type="button"
                data-rail-pinned-chat={id}
                aria-current={current ? 'page' : undefined}
                title={place.workingDir}
                onClick={() => open(id, place)}
                className="flex h-full min-w-0 flex-1 items-center gap-2 rounded-[8px] px-2.5 text-start text-body text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-border-focus"
              >
                {status
                  ? <RailStatusMark status={status} />
                  : (
                    <svg aria-hidden="true" width="12" height="12" viewBox="0 0 16 16" fill="currentColor" className="shrink-0 text-text-tertiary">
                      <path d="M9.8 1.2a.75.75 0 0 0-1.2.2L6.9 4.8 3.6 5.9a.75.75 0 0 0-.3 1.24L5.9 9.7l-3.6 3.6a.5.5 0 0 0 .7.7l3.6-3.6 2.56 2.6a.75.75 0 0 0 1.24-.3l1.1-3.3 3.4-1.7a.75.75 0 0 0 .2-1.2z" />
                    </svg>
                  )}
                <span className="min-w-0 flex-1 truncate">{place.title || id}</span>
                <span className="max-w-[40%] shrink-0 truncate text-caption text-text-tertiary">{folderName(place.workingDir)}</span>
              </button>
              <button
                type="button"
                onClick={() => marks.setPinned(id, false)}
                aria-label={`${t('rail.unpinChat')}: ${place.title || id}`}
                title={t('rail.unpinChat')}
                className="me-1 grid h-[22px] w-[22px] shrink-0 place-items-center rounded-[6px] text-text-tertiary opacity-0 hover:bg-surface-pressed hover:text-text-primary focus-visible:opacity-100 group-hover:opacity-100"
              >
                <XMarkIcon width={14} height={14} aria-hidden="true" />
              </button>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
