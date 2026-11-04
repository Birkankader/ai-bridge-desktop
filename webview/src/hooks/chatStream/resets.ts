/**
 * The four places the stream state is reset, and the placeholder that starts it.
 *
 * Each reset clears a different set of fields on purpose, and each leaves a
 * different set alone. They stay four functions with their own field lists:
 * do not merge them, and do not factor out a shared "reset the rest" helper —
 * a field added to such a helper would silently join every set.
 *
 * - startStreaming: a new placeholder starts receiving deltas.
 * - sealStreamingAssistant: the open reply is closed, the turn goes on.
 * - endStreaming: the turn is over (result, stop, error, STREAM_END).
 * - resetStreamState: the conversation is cleared or switched; nothing is flushed or ended.
 */
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import { flushPendingDeltas } from './deltas';
import { generateMessageId } from './messageList';
import { dropNativeFrame } from './nativeFrames';
import { appendMessage, showApiRetry, updateMessage, type ChatStreamRuntime } from './runtime';

/**
 * Start streaming helper - initializes all streaming refs.
 *
 * Leaves alone: pendingInputJsonToolIdRef, streamingApiMessageIdRef, rafIdRef,
 * controlRequestPendingRef, optimisticTurnUserIdRef.
 */
export function startStreaming(rt: ChatStreamRuntime, messageId: string): void {
  const {
    streamingMessageIdRef, pendingTextRef, pendingThinkingRef, pendingInputJsonRef, accumulatedInputJsonRef,
    pendingThinkingTokensRef, thinkingStartAtRef, activeBlockIndexRef, activeTextBlockIndexRef,
    activeThinkingBlockIndexRef, activeToolUseBlockIndexRef, turnStartBlockCountRef,
  } = rt.refs;
  const { setIsStreaming, setStreamingMessageId } = rt.set;
  setIsStreaming(true);
  setStreamingMessageId(messageId);
  streamingMessageIdRef.current = messageId;
  pendingTextRef.current = '';
  pendingThinkingRef.current = '';
  pendingInputJsonRef.current = '';
  accumulatedInputJsonRef.current = '';
  pendingThinkingTokensRef.current = null;
  thinkingStartAtRef.current = null;
  activeBlockIndexRef.current = -1;
  activeTextBlockIndexRef.current = -1;
  activeThinkingBlockIndexRef.current = -1;
  activeToolUseBlockIndexRef.current = -1;
  turnStartBlockCountRef.current = 0;
  rt.latest.onStreamStartRef.current?.(messageId);
}

// Ensure a streaming placeholder assistant message exists.
// Returns the current streamingMessageId (creating one if needed).
export function ensureStreamingPlaceholder(rt: ChatStreamRuntime): string {
  const { streamingMessageIdRef } = rt.refs;
  if (streamingMessageIdRef.current) {
    return streamingMessageIdRef.current;
  }
  const assistantMessageId = generateMessageId();
  const assistantMessage: LoadedMessageDto = {
    type: LoadedMessageType.Assistant,
    uuid: assistantMessageId,
    timestamp: new Date().toISOString(),
    message: { role: MessageRole.Assistant, content: [] } as LoadedMessageDto['message'],
    isStreaming: true,
  };
  // Locally created placeholder for the reply starting now — always last.
  appendMessage(rt, assistantMessage, true);
  startStreaming(rt, assistantMessageId);
  return assistantMessageId;
}

/**
 * Close off the assistant message that is currently streaming, so whatever we
 * insert next lands *below* it and stays put.
 *
 * An assistant turn renders as a single element. While it is still open every
 * delta makes it taller, which pushes anything already sitting beneath it
 * further down the screen — the message appears to slide away from where it
 * belongs (#220 for a message the user typed, #211 for a Stop hook's feedback
 * arriving mid-turn). Sealing here means later deltas open a fresh assistant
 * bubble underneath, leaving the inserted message anchored where it landed.
 *
 * No-op when nothing is streaming, so callers can seal unconditionally.
 *
 * Leaves alone: isStreaming (the turn goes on), onStreamEnd, rafIdRef,
 * thinkingStartAtRef, pendingThinkingTokensRef, the API retry.
 */
export function sealStreamingAssistant(rt: ChatStreamRuntime): void {
  const {
    streamingMessageIdRef, pendingTextRef, pendingThinkingRef, pendingInputJsonRef, activeBlockIndexRef,
    activeTextBlockIndexRef, activeThinkingBlockIndexRef, activeToolUseBlockIndexRef, turnStartBlockCountRef,
    accumulatedInputJsonRef, streamingApiMessageIdRef,
  } = rt.refs;
  const streamingId = streamingMessageIdRef.current;
  if (!streamingId) return;
  if (pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) {
    flushPendingDeltas(rt);
  }
  updateMessage(rt, streamingId, { isStreaming: false });
  streamingMessageIdRef.current = null;
  rt.set.setStreamingMessageId(null);
  activeBlockIndexRef.current = -1;
  activeTextBlockIndexRef.current = -1;
  activeThinkingBlockIndexRef.current = -1;
  activeToolUseBlockIndexRef.current = -1;
  turnStartBlockCountRef.current = 0;
  accumulatedInputJsonRef.current = '';
  streamingApiMessageIdRef.current = null;
}

/**
 * End streaming helper.
 *
 * Leaves alone: controlRequestPendingRef, optimisticTurnUserIdRef,
 * pendingThinkingTokensRef, thinkingStartAtRef, pendingInputJsonToolIdRef,
 * apiRecoveryStatus, contextWindowUsage, error.
 */
export function endStreaming(rt: ChatStreamRuntime): void {
  const {
    pendingTextRef, pendingThinkingRef, pendingInputJsonRef, streamingMessageIdRef, rafIdRef, activeBlockIndexRef,
    activeTextBlockIndexRef, activeThinkingBlockIndexRef, activeToolUseBlockIndexRef, turnStartBlockCountRef,
    accumulatedInputJsonRef, streamingApiMessageIdRef,
  } = rt.refs;
  const { setIsStreaming, setStreamingMessageId } = rt.set;
  // Flush any remaining delta (including input JSON)
  if ((pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) && streamingMessageIdRef.current) {
    flushPendingDeltas(rt);
  }
  if (rafIdRef.current) {
    cancelAnimationFrame(rafIdRef.current);
    rafIdRef.current = null;
  }

  const msgId = streamingMessageIdRef.current;
  if (msgId) {
    updateMessage(rt, msgId, { isStreaming: false });
    rt.latest.onStreamEndRef.current?.(msgId);
  }

  setIsStreaming(false);
  setStreamingMessageId(null);
  streamingMessageIdRef.current = null;
  activeBlockIndexRef.current = -1;
  activeTextBlockIndexRef.current = -1;
  activeThinkingBlockIndexRef.current = -1;
  activeToolUseBlockIndexRef.current = -1;
  turnStartBlockCountRef.current = 0;
  accumulatedInputJsonRef.current = '';
  streamingApiMessageIdRef.current = null;
  showApiRetry(rt, null);
}

/**
 * Reset all stream-related internal state (for clear conversation).
 * Drops the buffer without flushing it, and ends nothing: no updateMessage, no onStreamEnd.
 *
 * Leaves alone: systemInit, currentModelRef, pendingThinkingTokensRef,
 * thinkingStartAtRef, pendingInputJsonToolIdRef, lastSkillToolUseIdRef,
 * messages, error, authDiagnosis.
 */
export function resetStreamState(rt: ChatStreamRuntime): void {
  const {
    optimisticTurnUserIdRef, streamingMessageIdRef, streamingApiMessageIdRef, controlRequestPendingRef, pendingTextRef,
    pendingThinkingRef, pendingInputJsonRef, accumulatedInputJsonRef, activeBlockIndexRef, activeTextBlockIndexRef,
    activeThinkingBlockIndexRef, activeToolUseBlockIndexRef, turnStartBlockCountRef, rafIdRef,
  } = rt.refs;
  const { setApiRecoveryStatus, setContextWindowUsage, setIsStreaming, setStreamingMessageId } = rt.set;
  optimisticTurnUserIdRef.current = null;
  setApiRecoveryStatus(null);
  showApiRetry(rt, null);
  // NOTE: systemInit is NOT reset here — it is process-level state,
  // not session-level. system/init fires only once per CLI spawn.
  setContextWindowUsage(null);
  setIsStreaming(false);
  setStreamingMessageId(null);
  streamingMessageIdRef.current = null;
  streamingApiMessageIdRef.current = null;
  controlRequestPendingRef.current = false;
  pendingTextRef.current = '';
  pendingThinkingRef.current = '';
  pendingInputJsonRef.current = '';
  accumulatedInputJsonRef.current = '';
  activeBlockIndexRef.current = -1;
  activeTextBlockIndexRef.current = -1;
  activeThinkingBlockIndexRef.current = -1;
  activeToolUseBlockIndexRef.current = -1;
  turnStartBlockCountRef.current = 0;
  if (rafIdRef.current) {
    cancelAnimationFrame(rafIdRef.current);
    rafIdRef.current = null;
  }
  dropNativeFrame(rt);
}
