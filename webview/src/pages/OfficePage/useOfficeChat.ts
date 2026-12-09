import { useCallback, useEffect, useRef } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';

/** The most characters of one line, as the office server counts them (code points, trimmed). */
export const CHAT_MAX_CHARS = 280;
/** How often an open page renews its lease; the core lets one lapse after 45 seconds. */
export const LEASE_RENEW_MS = 20_000;
/** How many message ids are remembered to show a message that comes twice only once. */
const SEEN_IDS = 300;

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

/** The length of a line as the server counts it: characters, not UTF-16 units, after trimming. */
export function chatLength(text: string): number {
  return Array.from(text.trim()).length;
}

function isMessage(value: unknown): value is OfficeChatMessage {
  if (!value || typeof value !== 'object') return false;
  const message = value as Record<string, unknown>;
  return typeof message.id === 'number' && typeof message.user === 'string' && typeof message.text === 'string';
}

/** The messages of an `OFFICE_CHAT` push, leaving out any it cannot read. */
export function readChatMessages(payload: unknown): OfficeChatMessage[] {
  const messages = payload && typeof payload === 'object' ? (payload as { messages?: unknown }).messages : undefined;
  return Array.isArray(messages) ? messages.filter(isMessage) : [];
}

/**
 * The office's chat while its page is open: a lease (`WATCH_OFFICE_CHAT`) held while the page is in
 * view and renewed every {@link LEASE_RENEW_MS}, ended when it is hidden or closed; every line said
 * (`OFFICE_CHAT`) handed to `onMessage` once, however often it comes; and `say` for the user's own.
 */
export function useOfficeChat(onMessage: (message: OfficeChatMessage) => void): {
  say: (text: string) => Promise<SayOutcome>;
} {
  const { isConnected, send, sendRaw, subscribe } = useBridge();
  const onMessageRef = useRef(onMessage);
  useEffect(() => {
    onMessageRef.current = onMessage;
  });
  const seen = useRef({ ids: new Set<number>(), order: [] as number[] });

  // The user's own line comes with the answer and again as a push; it is shown once.
  const deliver = useCallback((message: OfficeChatMessage) => {
    const memory = seen.current;
    if (memory.ids.has(message.id)) return;
    memory.ids.add(message.id);
    memory.order.push(message.id);
    while (memory.order.length > SEEN_IDS) memory.ids.delete(memory.order.shift() as number);
    onMessageRef.current(message);
  }, []);

  useEffect(() => {
    if (!isConnected) return undefined;
    return subscribe(MessageType.OFFICE_CHAT, message => {
      for (const said of readChatMessages(message.payload)) deliver(said);
    });
  }, [isConnected, subscribe, deliver]);

  useEffect(() => {
    if (!isConnected) return undefined;
    let timer: ReturnType<typeof setInterval> | null = null;
    const renew = () => {
      sendRaw(MessageType.WATCH_OFFICE_CHAT, { watching: true });
    };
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
    return () => {
      document.removeEventListener('visibilitychange', change);
      stop();
    };
  }, [isConnected, sendRaw]);

  const say = useCallback(async (text: string): Promise<SayOutcome> => {
    const answer = await send<unknown>(MessageType.SEND_OFFICE_CHAT, { text });
    const fields = answer && typeof answer === 'object' ? (answer as Record<string, unknown>) : {};
    if (typeof fields.refused === 'string') return { refused: fields.refused };
    if (!isMessage(fields.message)) throw new Error('office chat');
    deliver(fields.message);
    return { message: fields.message };
  }, [send, deliver]);

  return { say };
}
