import type { ComponentProps } from 'react';
import { useNavigate } from 'react-router-dom';
import toast from 'react-hot-toast';
import { getAdapter } from '@/adapters';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useApi } from '@/contexts/ApiContext';
import { SessionMetaDto } from '@/dto';
import { useTranslation } from '@/i18n';
import { sessionToPath, withWorkingDir, withWorkspace } from '@/router/routes';
import { workingDirName, type ChildSessionRow } from '@/shared';
import { RailChatList } from './RailChatList';
import type { PinPlace, SessionMarks } from './useSessionMarks';
import { foldText } from '@/utils/textSearch';

/**
 * The pinned chats whose place is known, in pinning order, narrowed by the rail's search and by
 * [shows]: the rail's mode, so a chat pinned on the Chat side is not listed on the Code side and
 * the other way round. [found] says that the search found the place itself: its list then holds
 * all its chats but the pinned ones, so those are here whatever their title.
 */
export function pinnedRows(
  marks: SessionMarks,
  query: string,
  shows: (place: PinPlace) => boolean = () => true,
  found: (place: PinPlace) => boolean = () => false,
): Array<{ id: string; place: PinPlace }> {
  const wanted = foldText(query.trim());
  const rows: Array<{ id: string; place: PinPlace }> = [];
  for (const id of marks.pinned) {
    const place = marks.places?.get(id);
    if (!place || !shows(place)) continue;
    if (wanted && !foldText(place.title ?? '').includes(wanted) && !found(place)) continue;
    rows.push({ id, place });
  }
  return rows;
}

type ChatListProps = ComponentProps<typeof RailChatList>;

interface Props extends Pick<ChatListProps, 'currentSessionId' | 'tabStopId' | 'statusOf' | 'onFocusRow'> {
  marks: SessionMarks;
  query: string;
  /** Whether a pinned chat belongs to the rail's mode (Chat or Code). */
  shows?: (place: PinPlace) => boolean;
  /** Whether the search found the place a pinned chat is in (see `pinnedRows`). */
  found?: (place: PinPlace) => boolean;
  /** The chats this window has loaded: a pinned one among them tells its agent, its news and its child chats. */
  known?: readonly SessionMetaDto[];
  agentLabelOf?: ChatListProps['agentLabelOf'];
  /** What the rail calls the place of a chat. Left out, the folder's own name. */
  nameOf?: (place: PinPlace) => string | undefined;
  /** The chats a pinned chat started, nested under it (see `RailChatList`). */
  childChats?: Pick<NonNullable<ChatListProps['children']>, 'parentOfOpenChat' | 'onOpen'>;
  /** The chat open in this window was deleted here. */
  onOpenChatDeleted?: () => void;
  onNavigate: () => void;
}

/**
 * The pinned chats of every environment of the rail's mode, together at the top of the rail,
 * above the environments: the same rows with the same menu and keys as any other chat, and the
 * name of the place each one is in. A click opens the chat where it lives: the window moves to that
 * folder, as it does for a chat of another environment. A chat pinned by an older release appears
 * here once its environment has been opened, which is when the rail learns where it is.
 */
export function RailPinnedChats({
  marks, query, shows, found, known = [], currentSessionId, tabStopId, statusOf, agentLabelOf, nameOf, onFocusRow, childChats, onOpenChatDeleted, onNavigate,
}: Props) {
  const { t } = useTranslation('shell');
  const { t: tc } = useTranslation('common');
  const api = useApi();
  const navigate = useNavigate();
  const { confirm, confirmDialog } = useConfirmDialog();
  const rows = pinnedRows(marks, query, shows, found);
  const places = new Map(rows.map(({ id, place }) => [id, place]));
  const loaded = new Map(known.filter(({ id }) => places.has(id)).map((session) => [session.id, session]));
  // A chat of a place this window has not loaded: what the pin says about it, and no more.
  const sessions = rows.map(({ id, place }) => loaded.get(id)
    ?? Object.assign(new SessionMetaDto(), { id, title: place.title || id, sessionDir: place.workingDir }));
  const dirOf = (session: SessionMetaDto) => places.get(session.id)?.workingDir;

  /** Opens a chat in the folder and the workspace of [place], whatever this window is in. */
  const openIn = (place: PinPlace, sessionId: string) => {
    navigate(withWorkspace(withWorkingDir(sessionToPath(sessionId), place.workingDir), place.workspace ?? null));
    onNavigate();
  };
  const open = (session: SessionMetaDto) => {
    const place = places.get(session.id);
    if (place) openIn(place, session.id);
  };
  // A built-in child is a chat of its own beside the pinned one; a subagent of another agent has a dialog.
  const openChild = (child: ChildSessionRow, workingDir: string | null | undefined) => {
    const place = places.get(child.parentSessionId);
    if (child.kind === 'native' && place) openIn(place, child.id);
    else childChats?.onOpen(child, workingDir);
  };
  const openInNewWindow = (session: SessionMetaDto) => {
    getAdapter().openSession(session.id, dirOf(session)).catch((error) => {
      console.error('[RailPinnedChats] Failed to open session in a new window:', error);
    });
  };
  const failed = (error: unknown) => {
    toast.error(error instanceof Error ? error.message : String(error));
  };
  const rename = async (session: SessionMetaDto, title: string) => {
    const place = places.get(session.id);
    if (!place) return;
    await api.sessions.rename(session.id, title, place.workingDir);
    // The lists follow the core's news of a rename by themselves; the title kept with the pin does not.
    marks.setPinned(session.id, true, { ...place, title });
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
    await api.sessions.destroy(session.id, dirOf(session));
    marks.setPinned(session.id, false);
    if (session.id === currentSessionId) onOpenChatDeleted?.();
  };

  return (
    <>
      <RailChatList
        pinnedGroup
        sessions={sessions}
        limit={sessions.length}
        onLimitChange={() => {}}
        hasMore={false}
        onLoadMore={() => {}}
        currentSessionId={currentSessionId}
        tabStopId={tabStopId}
        statusOf={statusOf}
        originLabelOf={(session) => {
          const place = places.get(session.id);
          return place && (nameOf ? nameOf(place) : workingDirName(place.workingDir));
        }}
        agentLabelOf={(session) => (loaded.has(session.id) ? agentLabelOf?.(session) : undefined)}
        onFocusRow={onFocusRow}
        onSelect={open}
        onOpenInNewWindow={openInNewWindow}
        onRename={(session, title) => { rename(session, title).catch(failed); }}
        onDelete={(session) => { remove(session).catch(failed); }}
        marks={marks}
        placeOf={(session) => places.get(session.id) ?? null}
        empty={null}
        frame={(chats) => (
          <section aria-label={t('rail.pinnedChats')} data-rail-pinned-group className="shrink-0">
            <h2 className="mt-2 flex h-[32px] items-center ps-2.5 text-label font-medium text-text-tertiary">{t('rail.pinnedChats')}</h2>
            {chats}
          </section>
        )}
        children={childChats && { ...childChats, onOpen: openChild, workingDirOf: dirOf }}
      />
      {confirmDialog}
    </>
  );
}
