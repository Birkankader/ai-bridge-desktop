import type { EngineEventEnvelope } from '@/shared';
import type { LoadedMessageDto } from '../../types';

/** The newest send of a built-in chat, as its journal records say it stands. */
export interface LastNativeTurn {
  messageId: string;
  runId: string;
  /** The text the send carried, as the journal recorded it (no attachment chip). */
  content: string;
  /** Its `turn_ended` is in the journal: completed, failed, cancelled or out of budget. */
  ended: boolean;
  /** A `turn_withdrawn` already took it back. */
  withdrawn: boolean;
  /** The user did not send it (a goal's turn, a headless run). */
  fromApp: boolean;
  /** It carried a team template, which the core will not send again. */
  team: boolean;
}

/**
 * The last turn of a built-in chat, read from the journal rows the chat holds. Regenerate and
 * Edit and resend are offered only for it: the core takes back the last turn and nothing older.
 */
export function lastNativeTurn(messages: LoadedMessageDto[]): LastNativeTurn | undefined {
  let start: EngineEventEnvelope | undefined;
  let frames: EngineEventEnvelope[] = [];
  for (const message of messages) {
    const events = message.nativeEvents;
    if (!events) continue;
    for (let index = events.length - 1; index >= 0; index--) {
      const frame = events[index];
      if (frame.event.type !== 'turn_started') continue;
      if (!start || frame.seq > start.seq) {
        start = frame;
        frames = events;
      }
      break;
    }
  }
  if (!start || start.event.type !== 'turn_started') return undefined;
  const { runId } = start;
  let ended = false;
  let withdrawn = false;
  for (let index = frames.length - 1; index >= 0 && frames[index].seq > start.seq; index--) {
    const { event } = frames[index];
    if (event.type === 'turn_ended' && frames[index].runId === runId) ended = true;
    if (event.type === 'turn_withdrawn' && event.withdrawnRunId === runId) withdrawn = true;
  }
  return {
    messageId: start.event.messageId,
    runId,
    content: start.event.content,
    ended,
    withdrawn,
    fromApp: !!start.event.origin,
    team: !!start.event.attachments?.some(attachment => attachment.type === 'team'),
  };
}

/** Whether the last turn of the chat may be taken back and its message sent again. */
export function canRegenerateTurn(messages: LoadedMessageDto[], sendUuid: string, isStreaming: boolean): boolean {
  if (isStreaming) return false;
  const turn = lastNativeTurn(messages);
  return !!turn && turn.messageId === sendUuid && turn.ended && !turn.withdrawn && !turn.fromApp && !turn.team;
}
