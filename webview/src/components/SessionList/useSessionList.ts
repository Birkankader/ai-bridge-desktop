import { useState, useMemo, useCallback, useEffect, ReactNode } from 'react';
import { groupSessionsByDate, GroupedSessions } from './utils';
import { useSessionContext } from '@/contexts/SessionContext';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { SessionMetaDto } from '@/dto';
import { useTranslation } from '@/i18n';
import { foldText } from '@/utils/textSearch';

interface UseSessionListResult {
  sessions: SessionMetaDto[];
  currentSessionId: string | null;
  searchQuery: string;
  setSearchQuery: (value: string) => void;
  filteredSessions: SessionMetaDto[];
  groupedSessions: GroupedSessions;
  handleDeleteSession: (sessionId: string) => Promise<void>;
  renameSession: (sessionId: string, title: string) => Promise<void>;
  confirmDialog: ReactNode;
  /** Fetch the next page; pass to SessionList for infinite scroll. */
  loadMoreSessions: () => void;
  /** Sessions exist past the ones loaded. */
  hasMoreSessions: boolean;
}

const stepsOf = (folder: string) => folder.split(/[\\/]+/);

/** How many steps the folders of all these sessions begin with alike. */
function sharedSteps(sessions: SessionMetaDto[]): number {
  let shared: string[] | null = null;
  for (const { sessionDir } of sessions) {
    if (!sessionDir) continue;
    const steps = stepsOf(foldText(sessionDir));
    const before: string[] = shared ?? steps;
    const parts = before.findIndex((step, index) => step !== steps[index]);
    shared = parts < 0 ? before : before.slice(0, parts);
  }
  return shared?.length ?? 0;
}

function patternOf(searchQuery: string): RegExp | null {
  try {
    return new RegExp(searchQuery, 'i');
  } catch {
    return null;
  }
}

/**
 * Filter sessions by title, session id (uuid), or the directory the session
 * belongs to: as a regex, or as text without regard to case, accents and the
 * Turkish i's (`izin` finds `İzin`).
 *
 * The directory is searchable whether or not directories are currently
 * merged: typing a project name is a natural way to reach for a conversation
 * regardless of what the list happens to be showing. Only the part of it that
 * tells these sessions apart counts: a word of the folder they are all in
 * would find every one of them.
 */
export function filterSessionsByQuery(sessions: SessionMetaDto[], searchQuery: string): SessionMetaDto[] {
  const text = foldText(searchQuery.trim());
  if (!text) return sessions;
  const shared = sharedSteps(sessions);
  const pattern = patternOf(searchQuery);
  const has = (field: string, typed: string) => pattern?.test(field) || foldText(field).includes(typed);
  return sessions.filter((session) => (
    has(session.title, text) || has(session.id, text)
      || has(stepsOf(session.sessionDir ?? '').slice(shared).join('/'), text.replace(/\\/g, '/'))
  ));
}

/**
 * Hook bundling the session list control logic (search filter, date grouping, delete confirmation).
 * Shared by the session dropdown and the left session panel. The session select behavior
 * differs per caller (dropdown = switch the current tab, panel = open a new tab), so it is not part of this hook.
 */
export function useSessionList(): UseSessionListResult {
  const {
    sessions,
    currentSessionId,
    deleteSession,
    renameSession,
    loadMoreSessions,
    loadAllSessions,
    hasMoreSessions,
  } = useSessionContext();
  const { confirmDialog, confirm } = useConfirmDialog();
  const { t } = useTranslation('common');
  const [searchQuery, setSearchQuery] = useState('');

  // Searching filters what the client holds, so it can only be honest once the
  // client holds everything. A query that matched a session in a page never
  // fetched would otherwise report "no matching sessions" about a session that
  // exists. Paging serves the common case (pick a recent conversation); typing
  // a query is the user saying they want the rest.
  useEffect(() => {
    if (searchQuery.trim() && hasMoreSessions) {
      void loadAllSessions();
    }
  }, [searchQuery, hasMoreSessions, loadAllSessions]);

  const filteredSessions = useMemo(() => filterSessionsByQuery(sessions, searchQuery), [sessions, searchQuery]);

  const groupedSessions = useMemo(() => {
    return groupSessionsByDate(filteredSessions);
  }, [filteredSessions]);

  const handleDeleteSession = useCallback(async (sessionId: string) => {
    const session = sessions.find(s => s.id === sessionId);
    const confirmed = await confirm({
      title: t('sessionList.deleteSession'),
      message: t('sessionList.deleteConfirm.message', { title: session?.title ?? sessionId }),
      confirmLabel: t('sessionList.deleteConfirm.confirm'),
      cancelLabel: t('confirmDialog.cancel'),
      variant: 'danger',
    });
    if (confirmed) {
      await deleteSession(sessionId);
    }
  }, [sessions, confirm, deleteSession, t]);

  return {
    sessions,
    currentSessionId,
    searchQuery,
    setSearchQuery,
    filteredSessions,
    groupedSessions,
    handleDeleteSession,
    renameSession,
    confirmDialog,
    loadMoreSessions,
    // While searching, the list fetches the remainder in one request (above), so
    // the scroll-driven page loader has to stand down. Left on, the two race:
    // filtering shortens the list, which reads as "ran out of rows", and the
    // scroll loader walks to the end a page at a time while the single request
    // it was supposed to leave to loadAllSessions never gets a turn. Measured
    // doing exactly that — four paged requests where one was intended.
    hasMoreSessions: searchQuery.trim() ? false : hasMoreSessions,
  };
}
