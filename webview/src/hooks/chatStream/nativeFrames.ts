import type { EngineEventEnvelope } from '@/shared';
import { projectNativeEvents } from './nativeProjection';
import type { ChatStreamRuntime } from './runtime';

/** What a reply streams many of; the window takes them once per frame rather than once each. */
const STREAMED = new Set(['text_delta', 'reasoning_delta', 'tool_output_delta', 'provider_frame', 'provider_anomaly', 'usage']);

type Pending = { envelopes: EngineEventEnvelope[]; frame: number | null };
const pendingByRuntime = new WeakMap<ChatStreamRuntime, Pending>();

/**
 * Projects a live record into the chat. A streamed one waits for the next animation frame with the
 * others of that frame; any other record first takes along what waits, so rows change in journal order
 * and what the handler does next (ending the stream, an error) sees them.
 */
export function projectLiveEvent(rt: ChatStreamRuntime, envelope: EngineEventEnvelope): void {
  let pending = pendingByRuntime.get(rt);
  if (!pending) {
    pending = { envelopes: [], frame: null };
    pendingByRuntime.set(rt, pending);
  }
  pending.envelopes.push(envelope);
  if (!STREAMED.has(envelope.event.type)) {
    flushNativeFrame(rt);
  } else if (pending.frame === null) {
    pending.frame = requestAnimationFrame(() => flushNativeFrame(rt));
  }
}

/** Projects every record that waits for a frame now. */
export function flushNativeFrame(rt: ChatStreamRuntime): void {
  const pending = pendingByRuntime.get(rt);
  if (!pending) return;
  if (pending.frame !== null) {
    cancelAnimationFrame(pending.frame);
    pending.frame = null;
  }
  if (pending.envelopes.length === 0) return;
  const envelopes = pending.envelopes;
  pending.envelopes = [];
  rt.set.setMessages(previous => projectNativeEvents(previous, envelopes));
}

/** Forgets what waits, for a chat that was cleared, switched or closed. */
export function dropNativeFrame(rt: ChatStreamRuntime): void {
  const pending = pendingByRuntime.get(rt);
  if (!pending) return;
  if (pending.frame !== null) cancelAnimationFrame(pending.frame);
  pendingByRuntime.delete(rt);
}
