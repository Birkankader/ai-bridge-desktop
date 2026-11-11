import { useEffect, useRef, useState, type ComponentProps } from 'react';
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

/**
 * The chats under one environment: the pinned ones, then newest first. The first few,
 * every pinned one, the one that is open or doing something wherever it sits in the
 * list, and "Show more".
 */
export function RailChatList(props: Props) {
  const {
    sessions: allSessions, limit = CHATS_SHOWN, onLimitChange, hasMore, onLoadMore, currentSessionId, tabStopId, statusOf,
    originLabelOf, agentLabelOf, onFocusRow, onSelect, onOpenInNewWindow, onRename, onDelete, empty, marks, view = DEFAULT_RAIL_VIEW, searching = false, children, placeOf,
  } = props;
  const { t } = useTranslation('shell');

  // The rail learns where a pinned chat is from the list that holds it: a chat pinned by an older
  // release has no place yet, and a renamed chat has an old title. Told once per difference.
  const told = useRef(new Set<string>());
  useEffect(() => {
    if (!marks || !placeOf) return;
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
  }, [allSessions, marks, placeOf]);

  // A pinned chat whose place is known is in the Pinned group at the top of the rail, not here.
  const hoisted = (session: SessionMetaDto) => Boolean(marks && placeOf && marks.pinned.has(session.id) && marks.places?.has(session.id));
  const sessions = placeOf ? allSessions.filter(session => !hoisted(session)) : allSessions;

  // The open chat, the parent of an open child and a chat at work stay listed whatever the view:
  // a window never loses its own chat, an archived one included.
  const keeps = (sessionId: string) => sessionId === currentSessionId
    || sessionId === children?.parentOfOpenChat || statusOf(sessionId) !== null;
  const ordered = marks
    ? applyRailView(sessions, view, { archived: marks.archived, pinned: marks.pinned, keep: keeps, searching, locale: i18n.language })
    : sessions;
  if (ordered.length === 0 && !hasMore) {
    return empty ? <p className="px-2.5 py-1.5 text-[1rem] text-text-tertiary">{empty}</p> : null;
  }
  const shown = ordered.filter((session, index) => (
    index < limit || marks?.pinned.has(session.id) || keeps(session.id)
  ));
  const canShowMore = ordered.length > shown.length || hasMore;
  // An archived row leaves the list, and the button that was focused leaves with it: focus goes to
  // the neighbour that stays, so the keyboard does not start again from the page.
  const archive = (session: SessionMetaDto) => {
    if (!marks) return;
    const archiving = !marks.archived.has(session.id);
    if (archiving && !keeps(session.id)) {
      const at = shown.findIndex(row => row.id === session.id);
      const neighbour = shown[at + 1] ?? shown[at - 1];
      if (neighbour) {
        window.setTimeout(() => {
          document.querySelector<HTMLElement>(`[data-rail-session="${neighbour.id}"]`)?.focus();
        }, 0);
      }
    }
    marks.setArchived(session.id, archiving);
  };
  const showMore = () => {
    onLimitChange(limit + CHATS_MORE);
    if (hasMore && sessions.length < limit + CHATS_MORE) onLoadMore();
  };

  return (
    <ul className="flex flex-col gap-0.5">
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
            unread: marks.isUnread(session.id, session.updatedAt),
            onTogglePin: () => {
              const next = !marks.pinned.has(session.id);
              const place = next ? placeOf?.(session) : null;
              if (place) marks.setPinned(session.id, next, place);
              else marks.setPinned(session.id, next);
            },
            archived: marks.archived.has(session.id),
            onToggleArchive: () => archive(session),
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
            className="flex h-[30px] w-full items-center rounded-[8px] px-2.5 text-start text-[1rem] text-text-tertiary hover:bg-surface-hover hover:text-text-secondary focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-border-focus"
          >
            {t('rail.showMore')}
          </button>
        </li>
      )}
    </ul>
  );
}
