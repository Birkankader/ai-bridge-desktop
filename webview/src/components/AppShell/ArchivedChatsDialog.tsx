import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import toast from 'react-hot-toast';
import { XMarkIcon } from '@heroicons/react/24/outline';
import { Dialog } from '@/components/Dialog';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useApi } from '@/contexts/ApiContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import type { SessionMetaDto } from '@/dto';
import { useTranslation } from '@/i18n';
import { getRelativeTime } from '@/components/SessionList/utils';
import { sessionToPath, withRootDir, withWorkingDir, withWorkspace } from '@/router/routes';
import { MessageType } from '@/shared';
import type { Environment } from './environments';
import { newestArchivedFirst } from './railView';
import type { SessionMarks } from './useSessionMarks';

const PAGE_SIZE = 20;

interface Props {
  environment: Environment;
  includeNested: boolean;
  marks: SessionMarks;
  agentLabelOf: (session: SessionMetaDto) => string | undefined;
  /** The chat this window has open, if any: deleting it from here leaves it, as the rail's own delete does. */
  openSessionId?: string | null;
  /** The chat open in this window was deleted here. */
  onOpenChatDeleted?: () => void;
  /** The window moved to a chat: a narrow rail closes. */
  onNavigate: () => void;
  onClose: () => void;
}

/**
 * The chats of one environment the user archived, newest archive first: open one, bring it back
 * to the rail, or delete it. The list comes from the core's archive filter (`GET_SESSIONS` with
 * `archived: 'only'`), so it is complete however far down the history a chat sits.
 */
export function ArchivedChatsDialog({
  environment, includeNested, marks, agentLabelOf, openSessionId = null, onOpenChatDeleted, onNavigate, onClose,
}: Props) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const api = useApi();
  const { subscribe, isConnected } = useBridgeContext();
  const navigate = useNavigate();
  const { confirm, confirmDialog } = useConfirmDialog();
  const closeRef = useRef<HTMLButtonElement>(null);
  const { mainProject } = environment;
  const workspaceId = environment.workspace?.id ?? null;
  const nested = includeNested && !workspaceId;

  const [sessions, setSessions] = useState<SessionMetaDto[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [isLoading, setIsLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [limit, setLimit] = useState(PAGE_SIZE);
  // A later request wins: an answer for a list that has since been asked for again is dropped.
  const request = useRef(0);

  const load = useCallback(async () => {
    const ticket = ++request.current;
    try {
      const result = await api.sessions.index(mainProject, nested, { limit }, workspaceId, 'only');
      if (ticket !== request.current) return;
      setSessions(result.sessions);
      setHasMore(result.hasMore);
      setFailed(false);
    } catch (error) {
      console.error('[ArchivedChatsDialog] Failed to load the archived chats of', mainProject, error);
      if (ticket === request.current) setFailed(true);
    } finally {
      if (ticket === request.current) setIsLoading(false);
    }
  }, [api, mainProject, nested, workspaceId, limit]);

  useEffect(() => {
    if (isConnected) void load();
  }, [isConnected, load]);

  // A chat archived or brought back in another window, or deleted, changes this list.
  useEffect(() => {
    const unsubscribeMarks = subscribe(MessageType.SESSION_MARKS_CHANGED, () => { void load(); });
    const unsubscribeSessions = subscribe(MessageType.SESSIONS_UPDATED, () => { void load(); });
    return () => {
      unsubscribeMarks();
      unsubscribeSessions();
    };
  }, [subscribe, load]);

  // What was just brought back leaves at once, before the core has answered again.
  const rows = useMemo(
    () => newestArchivedFirst(sessions.filter(session => marks.archived.has(session.id)), marks.archived),
    [sessions, marks.archived],
  );

  const open = (session: SessionMetaDto) => {
    const dir = session.sessionDir ?? mainProject;
    const path = withWorkspace(withWorkingDir(sessionToPath(session.id), dir), workspaceId);
    navigate(withRootDir(path, mainProject, dir));
    onNavigate();
    onClose();
  };
  const remove = async (session: SessionMetaDto) => {
    const confirmed = await confirm({
      title: tc('sessionList.deleteSession'),
      message: tc('sessionList.deleteConfirm.message', { title: session.title }),
      confirmLabel: tc('sessionList.deleteConfirm.confirm'),
      cancelLabel: tc('confirmDialog.cancel'),
      variant: 'danger',
    });
    if (!confirmed) return;
    try {
      await api.sessions.destroy(session.id, session.sessionDir ?? mainProject);
      focusAfterLeaving(session);
      setSessions(previous => previous.filter(row => row.id !== session.id));
      // The window must not stay on a chat that no longer exists.
      if (openSessionId !== null && session.id === openSessionId) onOpenChatDeleted?.();
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  };

  const archivedOn = (session: SessionMetaDto) => {
    const at = Date.parse(marks.archived.get(session.id) ?? '');
    return Number.isFinite(at) ? getRelativeTime(new Date(at)) : null;
  };
  // A row that leaves takes the focused button with it: focus goes to the next row, or to Close.
  const focusAfterLeaving = (session: SessionMetaDto) => {
    const at = rows.findIndex(row => row.id === session.id);
    const neighbour = rows[at + 1] ?? rows[at - 1];
    window.setTimeout(() => {
      const target = neighbour
        ? document.querySelector<HTMLElement>(`[data-archived-session="${neighbour.id}"] button`)
        : null;
      (target ?? closeRef.current)?.focus();
    }, 0);
  };
  const button = 'h-[28px] rounded-[6px] px-2 text-label text-text-secondary hover:bg-surface-hover hover:text-text-primary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus';

  return (
    <>
      <Dialog
        label={t('rail.archivedTitle', { name: environment.name })}
        onClose={onClose}
        initialFocus={closeRef}
        className="flex w-full max-w-xl flex-col overflow-hidden rounded-lg border border-border-default bg-surface-raised shadow-token-md"
      >
        <header className="flex items-center gap-2 border-b border-border-default px-4 py-2">
          <h2 className="m-0 min-w-0 flex-1 truncate text-body font-semibold">{t('rail.archivedTitle', { name: environment.name })}</h2>
          <button
            ref={closeRef}
            type="button"
            onClick={onClose}
            aria-label={tc('confirmDialog.close')}
            className="grid h-7 w-7 place-items-center rounded-md text-text-secondary hover:bg-surface-hover hover:text-text-primary"
          >
            <XMarkIcon aria-hidden="true" className="h-4 w-4" />
          </button>
        </header>
        <div data-archived-chats className="min-h-[120px] overflow-y-auto p-2">
          {rows.length === 0 && !hasMore ? (
            <p className="px-2.5 py-3 text-body text-text-tertiary">
              {isLoading ? tc('sessionList.loadingSessions') : t(failed ? 'rail.archivedFailed' : 'rail.archivedEmpty')}
            </p>
          ) : (
            <ul className="flex flex-col gap-0.5">
              {rows.map((session) => {
                const agent = agentLabelOf(session);
                const when = archivedOn(session);
                return (
                  <li key={session.id} data-archived-session={session.id} className="flex items-center gap-2 rounded-[8px] px-2.5 py-1.5 hover:bg-surface-hover">
                    <div className="min-w-0 flex-1">
                      <div title={session.title} className="truncate text-title text-text-primary">{session.title}</div>
                      <div className="truncate text-label text-text-tertiary">
                        {[agent, when ? t('rail.archivedAt', { when }) : null].filter(Boolean).join(' · ')}
                      </div>
                    </div>
                    <button type="button" className={button} onClick={() => open(session)}>{t('rail.open')}</button>
                    <button type="button" className={button} onClick={() => { focusAfterLeaving(session); void marks.setArchived(session.id, false); }}>{t('rail.unarchiveChat')}</button>
                    <button type="button" className={`${button} !text-state-error-fg`} onClick={() => { void remove(session); }}>
                      {tc('sessionList.deleteSession')}
                    </button>
                  </li>
                );
              })}
              {hasMore && (
                <li>
                  <button
                    type="button"
                    onClick={() => setLimit(current => current + PAGE_SIZE)}
                    className="flex h-[30px] w-full items-center rounded-[8px] px-2.5 text-start text-body text-text-tertiary hover:bg-surface-hover hover:text-text-secondary focus-visible:outline focus-visible:outline-2 focus-visible:outline-border-focus"
                  >
                    {t('rail.showMore')}
                  </button>
                </li>
              )}
            </ul>
          )}
        </div>
      </Dialog>
      {confirmDialog}
    </>
  );
}
