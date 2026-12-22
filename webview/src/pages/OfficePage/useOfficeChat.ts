import { useCallback, useEffect, useRef, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import { readInteraction, type Interaction } from './room/acts';

/** The most characters of one line, as the office server counts them (code points, trimmed). */
export const CHAT_MAX_CHARS = 280;
/** How often an open page renews its lease; the core lets one lapse after 45 seconds. */
export const LEASE_RENEW_MS = 20_000;
/** How many message ids are remembered to show a message that comes twice only once. */
const SEEN_IDS = 300;
/** The most lines the chat's history keeps, as the core does. */
export const HISTORY_MAX = 300;
/** How long a line stays in the chat's history after it was said, as the core and the server keep it. */
export const CHAT_KEEP_MS = 30 * 60_000;
/** How often an open page lets go of the lines no longer kept. */
export const CHAT_PRUNE_EVERY_MS = 60_000;

/** One line said in the office, as the office server sent it. */
export interface OfficeChatMessage {
  id: number;
  /** The person id the room uses. */
  user: string;
  text: string;
  at: number;
}

/** What the server did with a line: the message as it keeps it, or its code when it said no. */
export interface SayOutcome {
  message?: OfficeChatMessage;
  /** `tooFast`, `unknownInstall`, `noChat`, … */
  refused?: string;
}

/** What the server did with something asked to do: the interaction as it keeps it, or its code when it said no. */
export interface ActOutcome {
  interaction?: Interaction;
  /** `tooFast`, `unknownInstall`, `noInteractions`, … */
  refused?: string;
}

/** The length of a line as the server counts it: characters, not UTF-16 units, after trimming. */
export function chatLength(text: string): number {
  return Array.from(text.trim()).length;
}

function isMessage(value: unknown): value is OfficeChatMessage {
  if (!value || typeof value !== 'object') return false;
  const message = value as Record<string, unknown>;
  return typeof message.id === 'number' && typeof message.user === 'string' && typeof message.text === 'string';
}

function entriesOf(payload: unknown): unknown[] {
  const messages = payload && typeof payload === 'object' ? (payload as { messages?: unknown }).messages : undefined;
  return Array.isArray(messages) ? messages : [];
}

/** The messages of an `OFFICE_CHAT` push, leaving out any it cannot read and every interaction. */
export function readChatMessages(payload: unknown): OfficeChatMessage[] {
  return entriesOf(payload).filter(isMessage);
}

/**
 * Whether an `OFFICE_CHAT` push carries the lines the server kept from before the core listened:
 * history for the chat's list, not news for bubbles.
 */
export function isRecentPush(payload: unknown): boolean {
  return !!payload && typeof payload === 'object' && (payload as { recent?: unknown }).recent === true;
}

/** `lines` with `more` added: each id once, in id order (the order they were said), the newest {@link HISTORY_MAX}. */
export function mergeLines(lines: OfficeChatMessage[], more: OfficeChatMessage[]): OfficeChatMessage[] {
  const byId = new Map<number, OfficeChatMessage>();
  for (const line of [...lines, ...more]) if (!byId.has(line.id)) byId.set(line.id, line);
  return [...byId.values()].sort((a, b) => a.id - b.id).slice(-HISTORY_MAX);
}

/**
 * The lines of `lines` said at most {@link CHAT_KEEP_MS} before `serverNow` (the office server's
 * clock, in milliseconds), `lines` itself when none is older. A line without a time stays.
 */
export function keptLines(lines: OfficeChatMessage[], serverNow: number): OfficeChatMessage[] {
  const kept = lines.filter(line => typeof line.at !== 'number' || serverNow - line.at <= CHAT_KEEP_MS);
  return kept.length === lines.length ? lines : kept;
}

/** The interactions of an `OFFICE_CHAT` push: its entries with a kind and a target and no text. */
export function readChatInteractions(payload: unknown): Interaction[] {
  return entriesOf(payload).flatMap(entry => {
    if (isMessage(entry)) return [];
    const interaction = readInteraction(entry);
    return interaction ? [interaction] : [];
  });
}

/**
 * The office's chat while its page is open: a lease (`WATCH_OFFICE_CHAT`) held while the page is in
 * view and renewed every {@link LEASE_RENEW_MS}, ended when it is hidden or closed (while it is held
 * the core counts nothing as unread); every line said (`OFFICE_CHAT`) handed to `onMessage` once,
 * however often it comes, and every interaction (someone sent their figure somewhere in the room) to
 * `onInteraction` the same way; `say` for the user's own line and `interact` for the user's own
 * figure. The lease also says whether the window has the focus and its recent lines are open
 * (`historyOpen`), and is renewed at once when either changes. The lines of a `recent` push were said before and are not handed on: they are history.
 */
export function useOfficeChat(
  onMessage: (message: OfficeChatMessage) => void,
  onInteraction?: (interaction: Interaction) => void,
  historyOpen = false,
): {
  say: (text: string) => Promise<SayOutcome>;
  interact: (kind: string, target: string) => Promise<ActOutcome>;
} {
  const { isConnected, send, sendRaw, subscribe } = useBridge();
  const onMessageRef = useRef(onMessage);
  const onInteractionRef = useRef(onInteraction);
  useEffect(() => {
    onMessageRef.current = onMessage;
    onInteractionRef.current = onInteraction;
  });
  const historyOpenRef = useRef(historyOpen);
  const renewRef = useRef<(() => void) | null>(null);
  const seen = useRef({ ids: new Set<number>(), order: [] as number[] });

  // The user's own line comes with the answer and again as a push; it is shown once. Lines and
  // interactions share the server's ids.
  const fresh = useCallback((id: number): boolean => {
    const memory = seen.current;
    if (memory.ids.has(id)) return false;
    memory.ids.add(id);
    memory.order.push(id);
    while (memory.order.length > SEEN_IDS) memory.ids.delete(memory.order.shift() as number);
    return true;
  }, []);
  const deliver = useCallback((message: OfficeChatMessage) => {
    if (fresh(message.id)) onMessageRef.current(message);
  }, [fresh]);
  const deliverInteraction = useCallback((interaction: Interaction) => {
    if (fresh(interaction.id)) onInteractionRef.current?.(interaction);
  }, [fresh]);

  useEffect(() => {
    if (!isConnected) return undefined;
    return subscribe(MessageType.OFFICE_CHAT, message => {
      const recent = isRecentPush(message.payload);
      for (const said of readChatMessages(message.payload)) {
        if (recent) fresh(said.id);
        else deliver(said);
      }
      for (const done of readChatInteractions(message.payload)) deliverInteraction(done);
    });
  }, [isConnected, subscribe, fresh, deliver, deliverInteraction]);

  useEffect(() => {
    if (!isConnected) return undefined;
    let timer: ReturnType<typeof setInterval> | null = null;
    const renew = () => {
      sendRaw(MessageType.WATCH_OFFICE_CHAT, {
        watching: true,
        focused: document.hasFocus(),
        historyOpen: historyOpenRef.current,
      });
    };
    // The core tells of a tag while no page has the focus, and counts it until its line is on screen.
    const again = () => {
      if (timer !== null) renew();
    };
    renewRef.current = again;
    const start = () => {
      if (timer !== null) return;
      renew();
      timer = setInterval(renew, LEASE_RENEW_MS);
    };
    const stop = () => {
      if (timer === null) return;
      clearInterval(timer);
      timer = null;
      sendRaw(MessageType.WATCH_OFFICE_CHAT, { watching: false });
    };
    const change = () => {
      if (document.visibilityState === 'hidden') stop();
      else start();
    };
    change();
    document.addEventListener('visibilitychange', change);
    window.addEventListener('focus', again);
    window.addEventListener('blur', again);
    return () => {
      document.removeEventListener('visibilitychange', change);
      window.removeEventListener('focus', again);
      window.removeEventListener('blur', again);
      renewRef.current = null;
      stop();
    };
  }, [isConnected, sendRaw]);

  useEffect(() => {
    if (historyOpenRef.current === historyOpen) return;
    historyOpenRef.current = historyOpen;
    renewRef.current?.();
  }, [historyOpen]);

  const say = useCallback(async (text: string): Promise<SayOutcome> => {
    const answer = await send<unknown>(MessageType.SEND_OFFICE_CHAT, { text });
    const fields = answer && typeof answer === 'object' ? (answer as Record<string, unknown>) : {};
    if (typeof fields.refused === 'string') return { refused: fields.refused };
    if (!isMessage(fields.message)) throw new Error('office chat');
    deliver(fields.message);
    return { message: fields.message };
  }, [send, deliver]);

  const interact = useCallback(async (kind: string, target: string): Promise<ActOutcome> => {
    const answer = await send<unknown>(MessageType.INTERACT_IN_OFFICE, { kind, target });
    const fields = answer && typeof answer === 'object' ? (answer as Record<string, unknown>) : {};
    if (typeof fields.refused === 'string') return { refused: fields.refused };
    const interaction = readInteraction(fields.interaction);
    if (!interaction) throw new Error('office interaction');
    deliverInteraction(interaction);
    return { interaction };
  }, [send, deliverInteraction]);

  return { say, interact };
}

/** The office chat's history on the page, and how many of its lines came while it was closed. */
export interface OfficeChatHistory {
  /** Oldest first, each as the office server sent it. */
  lines: OfficeChatMessage[];
  /** Lines someone else said that came while `open` was false; 0 again once it is true. */
  unread: number;
}

/**
 * The office chat's history as the core heard it (the lines of the last half hour, in memory only):
 * read with `GET_OFFICE_CHAT` whenever `source` changes (the office's address while it is on, null
 * while it is off, which empties it), then kept current by `OFFICE_CHAT`. `me` is the user's person
 * id, whose own lines are never unread; `open` says whether the list is in view. A line leaves the
 * list {@link CHAT_KEEP_MS} after it was said, on the server's clock (`clockOffset`, how far it is
 * ahead of this computer's), so a page left open overnight shows nothing of yesterday; an unread
 * line that leaves is no longer counted.
 */
export function useOfficeChatHistory(
  source: string | null,
  me: string | null,
  open: boolean,
  clockOffset = 0,
): OfficeChatHistory {
  const { isConnected, send, subscribe } = useBridge();
  const [lines, setLines] = useState<OfficeChatMessage[]>([]);
  const [unread, setUnread] = useState(0);
  const known = useRef(new Set<number>());
  const openRef = useRef(open);
  const meRef = useRef(me);
  const clockRef = useRef(clockOffset);
  useEffect(() => {
    openRef.current = open;
    meRef.current = me;
    clockRef.current = clockOffset;
  });
  useEffect(() => {
    if (open) setUnread(0);
  }, [open]);

  useEffect(() => {
    const timer = setInterval(() => {
      setLines(current => keptLines(current, Date.now() + clockRef.current));
    }, CHAT_PRUNE_EVERY_MS);
    return () => clearInterval(timer);
  }, []);

  useEffect(() => {
    known.current = new Set();
    setLines([]);
    setUnread(0);
    if (!isConnected || source === null) return undefined;
    let live = true;
    const add = (more: OfficeChatMessage[]): OfficeChatMessage[] => {
      const now = Date.now() + clockRef.current;
      const added = keptLines(more, now).filter(line => !known.current.has(line.id));
      for (const line of added) known.current.add(line.id);
      if (added.length > 0) setLines(current => keptLines(mergeLines(current, added), now));
      return added;
    };
    const unsubscribe = subscribe(MessageType.OFFICE_CHAT, message => {
      const added = add(readChatMessages(message.payload));
      if (isRecentPush(message.payload) || openRef.current) return;
      const others = added.filter(line => line.user !== meRef.current).length;
      if (others > 0) setUnread(count => count + others);
    });
    send<unknown>(MessageType.GET_OFFICE_CHAT).then(
      answer => {
        if (live) add(readChatMessages(answer));
      },
      () => undefined,
    );
    return () => {
      live = false;
      unsubscribe();
    };
  }, [isConnected, source, send, subscribe]);

  // The unread lines are the newest someone else said: never more than such lines still listed.
  const others = lines.filter(line => line.user !== me).length;
  return { lines, unread: Math.min(unread, others) };
}
