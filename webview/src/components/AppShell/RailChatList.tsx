import { useEffect, useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react';
import toast from 'react-hot-toast';
import type { SessionMetaDto } from '@/dto';
import { i18n, useTranslation } from '@/i18n';
import type { ChildSessionRow } from '@/shared';
import { RailChildRow } from './RailChildRow';
import { RailSessionRow, type RailSessionStatus } from './RailSessionRow';
import { useChildSessions } from './useChildSessions';
import { applyRailView, DEFAULT_RAIL_VIEW, type RailView } from './railView';
import type { PinPlace, SessionMarks } from './useSessionMarks';

/** How many chats an opened environment shows before "Show more". */
export const CHATS_SHOWN = 8;
const CHATS_MORE = 20;

interface Props {
  sessions: readonly SessionMetaDto[];
  /** How many are shown; undefined is {@link CHATS_SHOWN}. The list asks for more through [onLimitChange]. */
  limit: number | undefined;
  onLimitChange: (limit: number) => void;
  /** Chats exist past the ones loaded. */
  hasMore: boolean;
  onLoadMore: () => void;
  currentSessionId: string | null;
  /** The row that is the list's Tab stop. */
  tabStopId: string | null;
  statusOf: (sessionId: string) => RailSessionStatus;
  originLabelOf?: (session: SessionMetaDto) => string | undefined;
  /** The chat's agent, named only when it is not the one a new chat would start on. */
  agentLabelOf?: (session: SessionMetaDto) => string | undefined;
  onFocusRow: (sessionId: string) => void;
  onSelect: (session: SessionMetaDto) => void;
  onOpenInNewWindow: (session: SessionMetaDto) => void;
  onRename: (session: SessionMetaDto, title: string) => void;
  onDelete: (session: SessionMetaDto) => void;
  /** What stands in for an empty list; null draws nothing. */
  empty: string | null;
  /** What is drawn around the chats, and only while there is one to draw: the name of their project. */
  frame?: (chats: ReactNode) => ReactNode;
  /** Told which chats the list has, whenever that changes. Must keep its identity between renders. */
  onListed?: (sessionIds: readonly string[]) => void;
  /** Which chats are pinned and unread. Left out, a list shows neither. */
  marks?: SessionMarks;
  /**
   * How the list is ordered and filtered (needs `marks`, which hold the archive). Left out, the
   * order is today's: pinned first, then the order the rows came in.
   */
  view?: RailView;
  /** The rail search has text: archived chats are listed too. */
  searching?: boolean;
  /**
   * Where a chat of this list is. With it, a pinned chat is listed in the rail's Pinned group
   * above the environments and left out here, and pinning tells the core the chat's place.
   */
  placeOf?: (session: SessionMetaDto) => PinPlace | null;
  /** This list is that Pinned group: its chats stay in it, and their places are the core's already. */
  pinnedGroup?: boolean;
  /** The chats this list's chats started, nested under them. Left out, a list shows none. */
  children?: {
    /** The folder a chat of this list lives in. */
    workingDirOf: (session: SessionMetaDto) => string | null | undefined;
    /** The root chat of the child chat that is open here. */
    parentOfOpenChat: string | null;
    onOpen: (row: ChildSessionRow, workingDir: string | null | undefined) => void;
  };
}

type RailChildren = NonNullable<Props['children']>;

/** A chat and, opened under it, the chats it started. */
function RailSessionGroup({ row, children, currentSessionId, tabStopId, statusOf, onFocusRow }: {
  row: ComponentProps<typeof RailSessionRow>;
  children: RailChildren;
  currentSessionId: string | null;
  tabStopId: string | null;
  statusOf: (sessionId: string) => RailSessionStatus;
  onFocusRow: (sessionId: string) => void;
}) {
  const { t } = useTranslation('shell');
  const { session, status } = row;
  // Open by itself where the work is: the open chat, the parent of an open child, a chat at work.
  // The user's own chevron wins afterwards.
  const [choice, setChoice] = useState<boolean | null>(null);
  const known = session.childCount ?? 0;
  const open = choice ?? (session.id === currentSessionId || session.id === children.parentOfOpenChat || (status !== null && known > 0));
  const workingDir = children.workingDirOf(session);
  const rows = useChildSessions(workingDir, session.id, open, status !== null);
  const count = Math.max(known, rows.length);
  const childToggle = count > 0 ? {
    open,
    label: t(open ? 'rail.hideChildChats' : 'rail.showChildChats', { title: session.title }),
    onToggle: () => setChoice(!open),
  } : undefined;
  return (
    <>
      <RailSessionRow {...row} childToggle={childToggle} />
      {open && rows.length > 0 && (
        <li>
          <ul data-rail-children className="ms-5 flex flex-col gap-0.5 border-s border-border-subtle ps-1.5">
            {rows.map((child) => (
              <RailChildRow
                key={child.id}
                row={child}
                current={child.id === currentSessionId}
                status={statusOf(child.id)}
                tabStop={child.id === tabStopId}
                onFocusRow={() => onFocusRow(child.id)}
                onOpen={() => children.onOpen(child, workingDir)}
              />
            ))}
          </ul>
        </li>
      )}
    </>
  );
}

const rowOf = (sessionId: string) => document.querySelector<HTMLElement>(`[data-rail-session="${sessionId}"]`);

/**
 * Where the keyboard goes on when the row of [sessionId] leaves a list that showed [ids]: to the
 * neighbour that stays, else to the chat in its new place, else to the environment's own row, or to
 * the search when it is of every project, which draws none. So it does not start again from the
 * page. Asked for while the row is still there.
 */
function wayOnFrom(sessionId: string, ids: readonly string[]): () => void {
  const at = ids.indexOf(sessionId);
  const neighbour = ids[at + 1] ?? ids[at - 1];
  const row = rowOf(sessionId);
  const heading = row?.closest('[data-rail-environment-key]')?.querySelector<HTMLElement>('[data-rail-environment]');
  const search = row?.closest('nav')?.querySelector<HTMLElement>('[role="searchbox"]');
  return () => {
    const next = (neighbour ? rowOf(neighbour) : null) ?? rowOf(sessionId) ?? heading
      ?? document.querySelector<HTMLElement>('[data-rail-environment]') ?? search;
    next?.focus();
  };
}

/**
 * The chats under one environment: the pinned ones, then newest first. The first few,
 * every pinned one, the one that is open or doing something wherever it sits in the
 * list, and "Show more".
 */
export function RailChatList(props: Props) {
  const {
    sessions: allSessions, limit = CHATS_SHOWN, onLimitChange, hasMore, onLoadMore, currentSessionId, tabStopId, statusOf,
    originLabelOf, agentLabelOf, onFocusRow, onSelect, onOpenInNewWindow, onRename, onDelete, empty, frame, onListed, marks, view = DEFAULT_RAIL_VIEW, searching = false, children, placeOf, pinnedGroup = false,
  } = props;
  const { t } = useTranslation('shell');

  // The rail learns where a pinned chat is from the list that holds it: a chat pinned by an older
  // release has no place yet, and a renamed chat has an old title. Told once per difference.
  const told = useRef(new Set<string>());
  useEffect(() => {
    if (!marks || !placeOf || pinnedGroup) return;
    for (const session of allSessions) {
      if (!marks.pinned.has(session.id)) continue;
      const place = placeOf(session);
      const known = marks.places?.get(session.id);
      if (!place || (known?.workingDir === place.workingDir && known?.title === place.title && known?.workspace === place.workspace)) continue;
      // The same place is never sent twice from one list, whatever the core makes of it.
      const key = `${session.id}\n${place.workingDir}\n${place.title ?? ''}\n${place.workspace ?? ''}`;
      if (told.current.has(key)) continue;
      told.current.add(key);
      marks.setPinned(session.id, true, place);
    }
  }, [allSessions, marks, placeOf, pinnedGroup]);

  // A pinned chat whose place is known is in the Pinned group at the top of the rail, not here.
  const hoists = Boolean(placeOf) && !pinnedGroup;
  const hoisted = (session: SessionMetaDto) => Boolean(marks?.pinned.has(session.id) && marks.places?.has(session.id));
  const sessions = hoists ? allSessions.filter(session => !hoisted(session)) : allSessions;

  // The open chat, the parent of an open child and a chat at work stay listed whatever the view:
  // a window never loses its own chat, an archived one included.
  const keeps = (sessionId: string) => sessionId === currentSessionId
    || sessionId === children?.parentOfOpenChat || statusOf(sessionId) !== null;
  const viewed = (by: RailView) => (marks
    ? applyRailView(sessions, by, { archived: marks.archived, pinned: marks.pinned, keep: keeps, searching, locale: i18n.language })
    : sessions);
  const ordered = viewed(view);
  const listedIds = ordered.map(({ id }) => id).join('\n');
  useEffect(() => { onListed?.(listedIds ? listedIds.split('\n') : []); }, [listedIds, onListed]);
  // A list that has chats and shows none says where they are: "No chats yet" would not be true.
  const whyEmpty = () => {
    if (allSessions.length === 0) return null;
    if (view.agent !== 'all' && viewed({ ...view, agent: 'all' }).length > 0) return t('rail.noneOfAgent');
    if (searching) return null;
    if (sessions.length === 0) return t('rail.allPinned');
    return t(sessions.length < allSessions.length ? 'rail.restArchived' : 'rail.allArchived');
  };
  const shown = ordered.filter((session, index) => (
    index < limit || marks?.pinned.has(session.id) || keeps(session.id)
  ));
  const shownIds = shown.map(({ id }) => id);
  // A row can also leave by itself with the keyboard on it: its chat was deleted, from its own menu
  // or in another window. Read now, because once it has left nothing says where the focus was.
  const list = useRef<HTMLUListElement>(null);
  const drawn = useRef<readonly string[]>([]);
  const focused = document.activeElement;
  const focusedId = list.current?.contains(focused)
    ? focused?.closest('li')?.querySelector<HTMLElement>('[data-rail-session]')?.dataset.railSession : undefined;
  const wayOn = focusedId && drawn.current.includes(focusedId) && !shownIds.includes(focusedId)
    ? wayOnFrom(focusedId, drawn.current) : null;
  useLayoutEffect(() => {
    drawn.current = shownIds;
    if (wayOn && document.activeElement === document.body) wayOn();
  });
  // The order of the pins with the ones just archived still in it: neighbours archived one after
  // the other find their turns again, whichever is taken back first.
  const pinOrder = useRef<readonly string[]>([]);
  if (ordered.length === 0 && !hasMore) {
    return empty ? <p className="px-2.5 py-1.5 text-body text-text-tertiary">{whyEmpty() ?? empty}</p> : null;
  }
  const canShowMore = ordered.length > shown.length || hasMore;
  // A row whose own menu sends it away (archived, pinned, unpinned) takes the focused button with it.
  const keepKeyboard = (session: SessionMetaDto) => {
    window.setTimeout(wayOnFrom(session.id, shownIds), 0);
  };
  const archive = async (session: SessionMetaDto) => {
    if (!marks) return;
    const archiving = !marks.archived.has(session.id);
    const wasPinned = marks.pinned.has(session.id);
    const pins = [...marks.pinned];
    if (pinOrder.current.filter((id) => marks.pinned.has(id)).join('\n') !== pins.join('\n')) pinOrder.current = pins;
    const pinsBehind = pinOrder.current.slice(pinOrder.current.indexOf(session.id) + 1);
    // Archiving unpins, so a row leaves the Pinned group even when its environment goes on listing it.
    if (archiving && (pinnedGroup || !keeps(session.id))) keepKeyboard(session);
    const kept = await marks.setArchived(session.id, archiving);
    if (!archiving || !kept) return;
    toast((shownToast) => (
      <span className="flex items-center gap-2">
        {t('rail.archived')}
        <button
          type="button"
          className="rounded px-1.5 py-0.5 text-label font-medium text-text-link hover:bg-surface-hover"
          onClick={() => {
            toast.dismiss(shownToast.id);
            void marks.setArchived(session.id, false).then((back) => {
              if (!back) return;
              // Archiving unpinned it: it goes back to its own turn among the pinned.
              if (wasPinned) marks.setPinned(session.id, true, placeOf?.(session) ?? undefined, pinsBehind);
              // The button that was pressed goes with its message; the row it brought back has the focus next.
              window.setTimeout(() => rowOf(session.id)?.focus(), 0);
            });
          }}
        >
          {t('rail.undo')}
        </button>
      </span>
    ), { duration: 5000 });
  };
  const showMore = () => {
    onLimitChange(limit + CHATS_MORE);
    if (hasMore && sessions.length < limit + CHATS_MORE) onLoadMore();
  };

  const chats = (
    <ul ref={list} className="flex flex-col gap-0.5">
      {shown.map((session) => {
        const row: ComponentProps<typeof RailSessionRow> = {
          session,
          current: session.id === currentSessionId,
          status: statusOf(session.id),
          tabStop: session.id === tabStopId,
          onFocusRow: () => onFocusRow(session.id),
          originLabel: originLabelOf?.(session),
          agentLabel: agentLabelOf?.(session),
          onSelect: () => onSelect(session),
          onOpenInNewWindow: () => onOpenInNewWindow(session),
          onRename: (title) => onRename(session, title),
          onDelete: () => onDelete(session),
          ...(marks ? {
            pinned: marks.pinned.has(session.id),
            inPinnedGroup: pinnedGroup,
            unread: marks.isUnread(session.id, session.updatedAt),
            onTogglePin: () => {
              const next = !marks.pinned.has(session.id);
              const place = next ? placeOf?.(session) : null;
              if (place || pinnedGroup) keepKeyboard(session);
              if (place) marks.setPinned(session.id, next, place);
              else marks.setPinned(session.id, next);
            },
            archived: marks.archived.has(session.id),
            onToggleArchive: () => { void archive(session); },
          } : {}),
        };
        return children
          ? (
            <RailSessionGroup
              key={session.id}
              row={row}
              children={children}
              currentSessionId={currentSessionId}
              tabStopId={tabStopId}
              statusOf={statusOf}
              onFocusRow={onFocusRow}
            />
          )
          : <RailSessionRow key={session.id} {...row} />;
      })}
      {canShowMore && (
        <li>
          <button
            type="button"
            onClick={showMore}
            className="flex h-[30px] w-full items-center rounded-[8px] px-2.5 text-start text-body text-text-tertiary hover:bg-surface-hover hover:text-text-secondary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          >
            {t('rail.showMore')}
          </button>
        </li>
      )}
    </ul>
  );
  return frame ? frame(chats) : chats;
}
