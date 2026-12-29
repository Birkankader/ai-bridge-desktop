/**
 * The transcripts this window holds in memory, so a chat it has shown (or is about to show) is on the
 * page the moment it is opened. A kept transcript is what stands there until `SESSION_LOADED` brings the
 * chat as it is on disk; it is never the truth, and nothing of it is written anywhere.
 *
 * Filled by ChatStreamProvider with the chat on screen as it changes, and by {@link prefetchTranscript}
 * with the newest page of a chat the user is about to open.
 */
import type { PointerEvent } from 'react';
import { getBridge } from '@/api/bridge/Bridge';
import { toInstance } from '@/dto/common';
import { isHarnessId, MessageType, type EngineEventEnvelope, type HarnessId, type NativeChatModel } from '@/shared';
import { LoadedMessageDto } from '@/types';
import { mergeOlderMessages } from './messageList';
import { prependNativeHistory, projectNativeHistory } from './nativeProjection';
import type { ContextWindowUsage } from './types';
import { restoredContextUsage } from './usage';

/** What a page of a chat says besides its messages. */
export interface TranscriptPlace {
  hasMore: boolean;
  /** The cursor of the next older page. */
  oldestUuid: string | null;
}

export interface Transcript extends TranscriptPlace {
  messages: LoadedMessageDto[];
  usage: ContextWindowUsage | null;
  nativeModel: NativeChatModel | null;
  harness: HarnessId | null;
  /** When it was last read or shown, in milliseconds. */
  at: number;
}

/** A page of a chat as `SESSION_LOADED` or `GET_SESSION_PAGE` brought it. */
export interface TranscriptPage extends TranscriptPlace {
  rows: LoadedMessageDto[];
  /** The first and last record of a built-in chat's page, by `seq`; null for any other chat. */
  seqs: { first: number; last: number } | null;
}

const MAX_TRANSCRIPTS = 16;
/** Rows of all kept transcripts together. A chat with its whole history open can hold thousands. */
const MAX_ROWS = 6000;

/** In the order they were last used, the newest last. */
const kept = new Map<string, Transcript>();
/** The lists that hold exactly what was read: nothing streamed onto them since. */
const asRead = new WeakSet<LoadedMessageDto[]>();

export function markAsRead(messages: LoadedMessageDto[]): LoadedMessageDto[] {
  asRead.add(messages);
  return messages;
}

export function isAsRead(messages: LoadedMessageDto[]): boolean {
  return asRead.has(messages);
}

export function transcriptOf(sessionId: string | null): Transcript | undefined {
  return sessionId === null ? undefined : kept.get(sessionId);
}

export function keepTranscript(sessionId: string, transcript: Transcript): void {
  kept.delete(sessionId);
  kept.set(sessionId, transcript);
  let rows = 0;
  for (const each of kept.values()) rows += each.messages.length;
  for (const [id, each] of kept) {
    if (id === sessionId || (kept.size <= MAX_TRANSCRIPTS && rows <= MAX_ROWS)) break;
    kept.delete(id);
    rows -= each.messages.length;
  }
}

export function forgetTranscript(sessionId: string): void {
  kept.delete(sessionId);
}

/** For tests: a window that has just opened. */
export function resetTranscripts(): void {
  kept.clear();
  asking.clear();
}

/** The rows and place in the payload of a newest page. */
export function readTranscriptPage(payload: Record<string, unknown>): TranscriptPage {
  const events = payload.runtimeId === 'native' && Array.isArray(payload.engineEvents)
    ? payload.engineEvents as EngineEventEnvelope[]
    : null;
  return {
    // A long built-in chat opens on its newest turns. What the chat shows now but folds out of older
    // records (its goal, its plan, its safety notices) comes with them, in journal order.
    rows: events
      ? projectNativeHistory([...(payload.earlierEngineEvents as EngineEventEnvelope[] | undefined ?? []), ...events])
      : payload.messages as LoadedMessageDto[],
    seqs: events && events.length > 0 ? { first: events[0].seq, last: events[events.length - 1].seq } : null,
    hasMore: payload.hasMore === true,
    oldestUuid: typeof payload.oldestUuid === 'string' ? payload.oldestUuid : null,
  };
}

/**
 * What the chat holds once [page] has come, given what the window kept of it. The very same list when
 * nothing was added since, so nothing is drawn again; the older pages the user had opened stay in front
 * of a page that reaches back to them; otherwise the page alone.
 */
export function joinPage(sessionId: string, before: Transcript | undefined, page: TranscriptPage): TranscriptPlace & { messages: LoadedMessageDto[] } {
  const alone = { messages: page.rows, hasMore: page.hasMore, oldestUuid: page.oldestUuid };
  if (!before || before.messages.length === 0 || page.rows.length === 0) return alone;
  const place = { hasMore: before.hasMore, oldestUuid: before.oldestUuid };

  if (page.seqs) {
    const { first, last } = page.seqs;
    const events = before.messages.find((row) => row.nativeEvents)?.nativeEvents ?? [];
    const oldest = Number(before.oldestUuid);
    const newest = events[events.length - 1]?.seq;
    // The kept records start at or before the page, and none is missing between the two.
    if (!before.oldestUuid || !(oldest <= first) || newest === undefined || newest < first - 1) return alone;
    if (newest === last && isAsRead(before.messages)) return { ...place, messages: before.messages };
    if (oldest === first) return alone;
    return { ...place, messages: prependNativeHistory(page.rows, sessionId, events.filter((frame) => frame.seq < first)) };
  }

  const first = page.rows[0].uuid;
  const last = page.rows[page.rows.length - 1].uuid;
  const at = first ? before.messages.findIndex((row) => row.uuid === first) : -1;
  if (at < 0) return alone;
  if (last && isAsRead(before.messages) && before.messages[before.messages.length - 1].uuid === last) {
    return { ...place, messages: before.messages };
  }
  return at === 0 ? alone : { ...place, messages: mergeOlderMessages(page.rows, before.messages.slice(0, at)) };
}

const asking = new Set<string>();
/** A transcript this young is not asked for again. */
const FRESH_MS = 4000;

/**
 * Read the newest page of a chat the user may open next. Never the chat on screen: that one is live.
 * A failure is silent; opening the chat then loads it as always and says what went wrong.
 */
export async function prefetchTranscript(sessionId: string, workingDir: string | null | undefined): Promise<void> {
  if (!workingDir || asking.has(sessionId)) return;
  const before = kept.get(sessionId);
  if (before && Date.now() - before.at < FRESH_MS) return;
  asking.add(sessionId);
  try {
    const payload = await getBridge().request<Record<string, unknown>>(MessageType.GET_SESSION_PAGE, { sessionId, workingDir });
    // The chat was opened, or grew here, while the page was on its way: what is there is newer.
    if (!Array.isArray(payload?.messages) || payload.notFound === true || kept.get(sessionId) !== before) return;
    const page = readTranscriptPage(payload);
    if (page.rows.length === 0) return;
    const { messages: rows, hasMore, oldestUuid } = joinPage(sessionId, before, page);
    const messages = markAsRead(isAsRead(rows) ? rows : rows.map(asMessage));
    const harness = payload.harness ?? payload.runtimeId ?? 'claude';
    keepTranscript(sessionId, {
      messages, hasMore, oldestUuid,
      usage: restoredContextUsage(messages),
      nativeModel: payload.runtimeId === 'native' ? (payload.nativeModel as NativeChatModel | null | undefined) ?? null : null,
      harness: isHarnessId(harness) ? harness : null,
      at: Date.now(),
    });
  } catch (error) {
    console.debug('[transcripts] a chat was not read ahead', error);
  } finally {
    asking.delete(sessionId);
  }
}

/** One entry with its nested types; one that has them already as it is. */
export function asMessage(raw: LoadedMessageDto): LoadedMessageDto {
  return raw instanceof LoadedMessageDto ? raw : toInstance(LoadedMessageDto, raw);
}

/** A pointer that only crosses a row on its way does not ask for its chat. */
const REST_MS = 70;
let resting: number | undefined;

/** For the tab or row of a chat: reads the chat ahead once the pointer rests on it. */
export function prefetchOnRest(sessionId: string, workingDir: string | null | undefined): {
  onPointerEnter: (event: PointerEvent) => void;
  onPointerLeave: () => void;
} {
  return {
    onPointerEnter: () => {
      window.clearTimeout(resting);
      resting = window.setTimeout(() => void prefetchTranscript(sessionId, workingDir), REST_MS);
    },
    onPointerLeave: () => window.clearTimeout(resting),
  };
}
