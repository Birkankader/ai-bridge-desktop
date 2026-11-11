import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import toast from 'react-hot-toast';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';

/** Where a pinned chat is, so the rail can list it without loading its environment. */
export interface PinPlace {
  workingDir: string;
  /** The chat's title when it was pinned, or when the rail last saw it. */
  title?: string;
  /** The workspace the chat belongs to, when it is in one. */
  workspace?: string;
}

/**
 * A place as the core keeps one: trimmed, and without a title or a workspace that is empty. The
 * rail compares what it would send with what the core answered, so both must read the same.
 */
export function pinPlace(workingDir: string | null | undefined, title?: string | null, workspace?: string | null): PinPlace | null {
  const dir = workingDir?.trim();
  if (!dir) return null;
  const place: PinPlace = { workingDir: dir };
  if (title?.trim()) place.title = title.trim();
  if (workspace?.trim()) place.workspace = workspace.trim();
  return place;
}

/** What the core keeps in projects.json about chats (`SessionMarks`). */
export interface SessionMarksPayload {
  pinnedSessions?: string[];
  /** The place of each pinned chat the rail has told the core about. */
  pinnedSessionPlaces?: Record<string, PinPlace>;
  seenSessions?: Record<string, string>;
  /** Activity before this counts as read for a chat with no seen time. Null: nothing is unread yet. */
  seenSince?: string | null;
  /** The chats the user archived, and when. Only the session rail leaves them out. */
  archivedSessions?: Record<string, string>;
}

/**
 * How far past the last look a chat's time must be to count as new. A chat's files
 * are written a moment after its turn ends, and those writes are not news.
 */
const UNREAD_MARGIN_MS = 2000;

/** Whether something happened in this chat after the user last had it on screen. */
export function isSessionUnread(marks: SessionMarksPayload, sessionId: string, updatedAt: Date | undefined): boolean {
  if (!updatedAt) return false;
  const seen = marks.seenSessions?.[sessionId] ?? marks.seenSince;
  if (!seen) return false;
  const seenAt = Date.parse(seen);
  return Number.isFinite(seenAt) && updatedAt.getTime() > seenAt + UNREAD_MARGIN_MS;
}

/** Pinned chats first, each part in the order it came in. */
export function pinnedFirst<T extends { id: string }>(sessions: readonly T[], pinned: ReadonlySet<string>): readonly T[] {
  if (!sessions.some(session => pinned.has(session.id))) return sessions;
  return [...sessions.filter(session => pinned.has(session.id)), ...sessions.filter(session => !pinned.has(session.id))];
}

export interface SessionMarks {
  pinned: ReadonlySet<string>;
  /**
   * Where each pinned chat is. A chat with a place is listed in the rail's Pinned group, above the
   * environments, and left out of its environment's own list.
   */
  places?: ReadonlyMap<string, PinPlace>;
  isUnread: (sessionId: string, updatedAt: Date | undefined) => boolean;
  /** [place] says where the chat is; pinning a chat that is already pinned only updates it. */
  setPinned: (sessionId: string, pinned: boolean, place?: PinPlace) => void;
  markSeen: (sessionId: string) => void;
  /** The archived chats and when each was archived. */
  archived: ReadonlyMap<string, string>;
  setArchived: (sessionId: string, archived: boolean) => void;
}

/** Which chats are pinned and unread: the core's answer, kept current across windows. */
export function useSessionMarks(): SessionMarks {
  const { t } = useTranslation('shell');
  const bridge = useBridgeContextOrNull();
  const send = bridge?.send;
  const subscribe = bridge?.subscribe;
  const isConnected = bridge?.isConnected;
  const [marks, setMarks] = useState<SessionMarksPayload>({});
  const pushed = useRef(false);

  useEffect(() => {
    if (!subscribe) return;
    return subscribe(MessageType.SESSION_MARKS_CHANGED, (message) => {
      pushed.current = true;
      setMarks(message.payload as SessionMarksPayload);
    });
  }, [subscribe]);

  useEffect(() => {
    if (!send || !isConnected) return;
    let alive = true;
    void send<SessionMarksPayload>(MessageType.GET_SESSION_MARKS, {}).then((answer) => {
      if (alive && !pushed.current && answer) setMarks(answer);
    }).catch((error) => {
      // No marks to draw: every chat reads as unpinned and read.
      console.warn('[useSessionMarks] GET_SESSION_MARKS failed', error);
    });
    return () => {
      alive = false;
    };
  }, [send, isConnected]);

  const setPinned = useCallback((sessionId: string, next: boolean, place?: PinPlace) => {
    // The first read may still be on its way and predates this; the push is newer.
    pushed.current = true;
    setMarks((current) => {
      const ids = current.pinnedSessions ?? [];
      const others = ids.filter(id => id !== sessionId);
      const { [sessionId]: known, ...places } = current.pinnedSessionPlaces ?? {};
      const kept = next ? place ?? known : undefined;
      return {
        ...current,
        // A chat that is already pinned keeps its turn in the pinning order.
        pinnedSessions: next ? (ids.includes(sessionId) ? ids : [...others, sessionId]) : others,
        pinnedSessionPlaces: kept ? { ...places, [sessionId]: kept } : places,
      };
    });
    // The push that follows says what was really saved, a failed write included.
    void send?.(MessageType.SET_SESSION_PINNED, { sessionId, pinned: next, ...(next && place ? { place } : {}) })?.catch((error: unknown) => {
      console.warn('[useSessionMarks] SET_SESSION_PINNED failed', error);
    });
  }, [send]);

  const markSeen = useCallback((sessionId: string) => {
    const seenAt = new Date().toISOString();
    pushed.current = true;
    setMarks(current => ({ ...current, seenSessions: { ...current.seenSessions, [sessionId]: seenAt } }));
    void send?.(MessageType.SET_SESSION_SEEN, { sessionId, seenAt })?.catch((error: unknown) => {
      console.warn('[useSessionMarks] SET_SESSION_SEEN failed', error);
    });
  }, [send]);

  const setArchived = useCallback((sessionId: string, next: boolean) => {
    pushed.current = true;
    setMarks((current) => {
      const { [sessionId]: _dropped, ...others } = current.archivedSessions ?? {};
      return {
        ...current,
        archivedSessions: next ? { ...others, [sessionId]: new Date().toISOString() } : others,
        // Archiving unpins, as the core does in the same write.
        ...(next ? { pinnedSessions: (current.pinnedSessions ?? []).filter(id => id !== sessionId) } : {}),
      };
    });
    // The push that follows says what was really saved; a failed write puts the list back.
    void send?.<{ status?: string }>(MessageType.SET_SESSION_ARCHIVED, { sessionId, archived: next })
      ?.then((answer) => {
        if (answer?.status === 'error') toast.error(t('rail.archiveFailed'));
      })
      .catch((error: unknown) => {
        console.warn('[useSessionMarks] SET_SESSION_ARCHIVED failed', error);
        toast.error(t('rail.archiveFailed'));
      });
  }, [send, t]);

  return useMemo(() => ({
    pinned: new Set(marks.pinnedSessions ?? []),
    places: new Map(Object.entries(marks.pinnedSessionPlaces ?? {})),
    archived: new Map(Object.entries(marks.archivedSessions ?? {})),
    setArchived,
    isUnread: (sessionId, updatedAt) => isSessionUnread(marks, sessionId, updatedAt),
    setPinned,
    markSeen,
  }), [marks, setPinned, markSeen, setArchived]);
}
