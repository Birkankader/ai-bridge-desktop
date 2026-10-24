import type { CliResultEvent } from '@/types/cli-events';
import { flushPendingDeltas } from '../deltas';
import { endStreaming } from '../resets';
import type { ChatStreamRuntime } from '../runtime';
import { pickModelUsage } from '../usage';

/** ── result ── */
export function handleResultEvent(rt: ChatStreamRuntime, cliEvent: CliResultEvent): void {
  const { pendingTextRef, pendingThinkingRef, pendingInputJsonRef, streamingMessageIdRef, currentModelRef } = rt.refs;
  const errorData = cliEvent.error;

  // Flush the remaining buffer
  if ((pendingTextRef.current || pendingThinkingRef.current || pendingInputJsonRef.current) && streamingMessageIdRef.current) {
    flushPendingDeltas(rt);
  }

  // Error handling
  if (errorData) {
    const err = new Error(errorData.message || 'Unknown error');
    rt.set.setError(err);
    rt.latest.onErrorRef.current?.(err);
  }

  // Update contextWindow/maxOutputTokens from modelUsage on the result event.
  // The result event has no top-level model, so the lookup key is primarily the
  // currentModelRef saved from system/init. modelUsage keys match the init model exactly
  // (e.g. both `claude-opus-4-8[1m]`). Fuzzy matching is kept just in case.
  const modelUsage = cliEvent.modelUsage;
  const currentModel = cliEvent.model ?? currentModelRef.current;
  const modelData = pickModelUsage(modelUsage, currentModel);
  if (modelData) {
    rt.set.setContextWindowUsage(prev => ({
      totalTokens: prev?.totalTokens ?? 0,
      contextWindow: modelData.contextWindow ?? prev?.contextWindow ?? 0,
      maxOutputTokens: modelData.maxOutputTokens ?? prev?.maxOutputTokens ?? 0,
    }));
  } else if (modelUsage && currentModel) {
    console.warn('[useChatStream] modelUsage key miss for', currentModel, 'keys:', Object.keys(modelUsage));
  }

  // End streaming
  endStreaming(rt);
}
