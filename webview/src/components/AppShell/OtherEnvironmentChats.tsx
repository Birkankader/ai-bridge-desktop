import { useCallback, useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import toast from 'react-hot-toast';
import { getAdapter } from '@/adapters';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { filterSessionsByQuery } from '@/components/SessionList/useSessionList';
import { getSessionOriginLabel } from '@/components/SessionList/utils';
import type { SessionMetaDto } from '@/dto';
import { useTranslation } from '@/i18n';
import { sessionToPath, withRootDir, withWorkingDir, withWorkspace } from '@/router/routes';
import type { Environment } from './environments';
import { RailChatList } from './RailChatList';
import type { RailSessionStatus } from './RailSessionRow';
import { useEnvironmentSessions } from './useEnvironmentSessions';
import type { RailView } from './railView';
import { pinPlace, type PinPlace, type SessionMarks } from './useSessionMarks';

interface Props {
  environment: Environment;
  query: string;
  includeNested: boolean;
  statusOf: (sessionId: string) => RailSessionStatus;
  agentLabelOf: (session: SessionMetaDto) => string | undefined;
  rovingId: string | null;
  onFocusRow: (sessionId: string) => void;
  onNavigate: () => void;
  marks?: SessionMarks;
  /** The rail's sort and filter. */
  view?: RailView;
}

/**
 * The chats under an environment this window is not in. A click moves the window
 * there; whatever the current chat is doing goes on, and the rail keeps showing it.
 */
export function OtherEnvironmentChats({ environment, query, includeNested, statusOf, agentLabelOf, rovingId, onFocusRow, onNavigate, marks, view }: Props) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const navigate = useNavigate();
  const { confirm, confirmDialog } = useConfirmDialog();
  const { sessions, isLoading, hasMore, loadMore, loadAll, rename, remove } = useEnvironmentSessions(environment, includeNested);
  // An order other than the last activity needs the whole list, as a search does.
  const needsAll = view !== undefined && view.sort !== 'activity';
  useEffect(() => {
    if (needsAll && hasMore) void loadAll();
  }, [needsAll, hasMore, loadAll]);
  const [limit, setLimit] = useState<number | undefined>(undefined);
  const { mainProject } = environment;
  const workspaceId = environment.workspace?.id ?? null;

  const rows = useMemo(() => filterSessionsByQuery(sessions, query), [sessions, query]);
  const isMerged = useMemo(
    () => includeNested && !workspaceId && rows.some((session) => session.sessionDir && session.sessionDir !== mainProject),
    [includeNested, workspaceId, rows, mainProject],
  );

  const placeOf = useCallback(
    (session: SessionMetaDto): PinPlace | null => pinPlace(session.sessionDir ?? mainProject, session.title, workspaceId),
    [mainProject, workspaceId],
  );

  const open = (session: SessionMetaDto) => {
    const dir = session.sessionDir ?? mainProject;
    const path = withWorkspace(withWorkingDir(sessionToPath(session.id), dir), workspaceId);
    navigate(withRootDir(path, mainProject, dir));
    onNavigate();
  };
  const openInNewWindow = (session: SessionMetaDto) => {
    getAdapter().openSession(session.id, session.sessionDir ?? mainProject).catch((error) => {
      console.error('[OtherEnvironmentChats] Failed to open session in a new window:', error);
    });
  };
  const failed = (error: unknown) => {
    toast.error(error instanceof Error ? error.message : String(error));
  };
  const handleDelete = async (session: SessionMetaDto) => {
    const confirmed = await confirm({
      title: tc('sessionList.deleteSession'),
      message: tc('sessionList.deleteConfirm.message', { title: session.title }),
      confirmLabel: tc('sessionList.deleteConfirm.confirm'),
      cancelLabel: tc('confirmDialog.cancel'),
      variant: 'danger',
    });
    if (confirmed) remove(session).catch(failed);
  };

  return (
    <>
      <RailChatList
        sessions={rows}
        limit={limit}
        onLimitChange={setLimit}
        hasMore={hasMore && !query.trim()}
        // An order other than the last activity needs everything: Show more asks for it again,
        // which is the way back when the first request failed.
        onLoadMore={() => { void (needsAll ? loadAll() : loadMore()); }}
        currentSessionId={null}
        tabStopId={rovingId}
        statusOf={statusOf}
        originLabelOf={isMerged ? (session) => getSessionOriginLabel(session.sessionDir, mainProject) : undefined}
        agentLabelOf={agentLabelOf}
        onFocusRow={onFocusRow}
        onSelect={open}
        onOpenInNewWindow={openInNewWindow}
        onRename={(session, title) => { rename(session, title).catch(failed); }}
        onDelete={(session) => { void handleDelete(session); }}
        marks={marks}
        view={view}
        placeOf={placeOf}
        searching={query.trim() !== ''}
        empty={query.trim() ? null : isLoading ? tc('sessionList.loadingSessions') : t('rail.noChats')}
      />
      {confirmDialog}
    </>
  );
}
