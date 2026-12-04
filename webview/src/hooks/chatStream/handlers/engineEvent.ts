import { isEngineEventEnvelope } from '@/shared';
import { projectLiveEvent } from '../nativeFrames';
import { ownsPush } from '../ownership';
import { endStreaming, startStreaming } from '../resets';
import type { ChatStreamRuntime } from '../runtime';

const sequenceByRuntime = new WeakMap<ChatStreamRuntime, Map<string, number>>();

export function handleEngineEvent(rt: ChatStreamRuntime, message: IPCMessage): void {
  if (!isEngineEventEnvelope(message.payload)) return;
  const envelope = message.payload;
  // A record names its chat. An empty chat takes the records of the chat it starts, never those of
  // a chat the window left.
  if (!ownsPush(rt, envelope.sessionId)) return;
  let sequences = sequenceByRuntime.get(rt);
  if (!sequences) { sequences = new Map(); sequenceByRuntime.set(rt, sequences); }
  if (envelope.seq <= (sequences.get(envelope.sessionId) ?? -1)) return;
  sequences.set(envelope.sessionId, envelope.seq);
  projectLiveEvent(rt, envelope);
  const event = envelope.event;
  if (event.type === 'turn_started') {
    rt.set.setError(null);
    startStreaming(rt, event.messageId);
  } else if (event.type === 'text_delta') {
    rt.refs.streamingMessageIdRef.current = event.messageId;
    rt.set.setStreamingMessageId(event.messageId);
  } else if (event.type === 'tool_started') {
    rt.latest.onToolUseStartRef.current?.(event.name);
  } else if (event.type === 'error' && event.code !== 'previous_run_interrupted') {
    // An earlier run the app closed at this start is not this turn's failure (see nativeProjection).
    const error = new Error(event.message);
    // A failed native turn is its own transcript row, with its "Switch model…" action; setting the
    // stream error as well printed the same sentence a second time in the banner below it.
    rt.latest.onErrorRef.current?.(error);
  } else if (event.type === 'turn_ended') {
    endStreaming(rt);
  }
}
