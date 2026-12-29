/**
 * useChatStream: the chat transcript of one session, kept live from the CLI's
 * stream. The public import path is `hooks/useChatStream` (a facade over this file).
 *
 * Module map (everything under hooks/chatStream/):
 * - types: the public option/return types and the small shared shapes
 * - state: the React state; streamRefs: the synchronous refs; runtime: both, per hook instance
 * - messageList, contentBlocks, usage: pure helpers over entries, blocks and token usage
 * - deltas: the RAF-throttled delta buffer; resets: the four reset sets and the placeholder
 * - actions: what the returned functions do
 * - handlers/*: one per CLI event kind (cliEvent dispatches) and the backend's own channels
 * - useStreamSubscriptions: the bridge subscriptions
 */
import { useCallback, useEffect } from 'react';
import type { EngineEventEnvelope } from '@/shared';
import type { Attachment, Context, LoadedMessageDto } from '@/types';
import * as actions from './actions';
import { dropNativeFrame } from './nativeFrames';
import * as resets from './resets';
import * as runtime from './runtime';
import { useChatStreamRuntime } from './runtime';
import { useChatStreamState } from './state';
import type { ContextWindowUsage, UseChatStreamOptions, UseChatStreamReturn } from './types';
import { useStreamSubscriptions } from './useStreamSubscriptions';

export function useChatStream(options: UseChatStreamOptions): UseChatStreamReturn {
  const { bridge, onStreamStart, onStreamEnd, onError, onSystemMessage, onToolUseStart, onControlRequestResult } = options;
  const { state, set } = useChatStreamState();
  const rt = useChatStreamRuntime(set, bridge.send);

  // Stabilize callbacks via refs (avoids useEffect dependency churn)
  rt.latest.onStreamStartRef.current = onStreamStart;
  if (options.sessionId) rt.latest.leftSessionIdRef.current = null;
  else if (rt.latest.sessionIdRef.current) rt.latest.leftSessionIdRef.current = rt.latest.sessionIdRef.current;
  rt.latest.sessionIdRef.current = options.sessionId;
  rt.latest.startingSessionIdRef.current = options.startingSessionId;
  rt.latest.onStreamEndRef.current = onStreamEnd;
  rt.latest.onErrorRef.current = onError;
  rt.latest.onSystemMessageRef.current = onSystemMessage;
  rt.latest.onControlRequestResultRef.current = onControlRequestResult;
  rt.latest.onToolUseStartRef.current = onToolUseStart;
  rt.latest.messagesRef.current = state.messages;
  rt.latest.bridgeSendRef.current = bridge.send;

  useStreamSubscriptions(rt, bridge.subscribe);

  // Do not flush a buffered stream after the view is gone.
  useEffect(() => {
    return () => {
      if (rt.refs.rafIdRef.current) {
        cancelAnimationFrame(rt.refs.rafIdRef.current);
      }
      dropNativeFrame(rt);
    };
  }, [rt]);

  const { isStreaming } = state;
  const addUserMessage = useCallback(
    (content: string, context?: Context[], attachments?: Attachment[], queueOnly = false) =>
      actions.addUserMessage(rt, isStreaming, content, context, attachments, queueOnly),
    [rt, isStreaming],
  );
  const addCommandEcho = useCallback((content: string) => actions.addCommandEcho(rt, content), [rt]);
  const clearMessages = useCallback(() => actions.clearMessages(rt), [rt]);
  const showMessages = useCallback((msgs: LoadedMessageDto[], usage: ContextWindowUsage | null) => actions.showMessages(rt, msgs, usage), [rt]);
  const loadMessages = useCallback((msgs: LoadedMessageDto[]) => actions.loadMessages(rt, msgs), [rt]);
  const prependOlderMessages = useCallback((msgs: LoadedMessageDto[]) => actions.prependOlderMessages(rt, msgs), [rt]);
  const prependNativeEvents = useCallback((sessionId: string, older: EngineEventEnvelope[]) => actions.prependNativeEvents(rt, sessionId, older), [rt]);
  const appendMessage = useCallback((message: LoadedMessageDto, atEnd = false) => runtime.appendMessage(rt, message, atEnd), [rt]);
  const updateMessage = useCallback((id: string, updates: Partial<LoadedMessageDto>) => runtime.updateMessage(rt, id, updates), [rt]);
  const retry = useCallback((messageId: string) => actions.retry(rt, isStreaming, messageId), [rt, isStreaming]);
  const stop = useCallback(() => actions.stop(rt), [rt]);
  const reportSendError = useCallback(
    (sendError: Error, userMessageId?: string, discard?: boolean) => actions.reportSendError(rt, sendError, userMessageId, discard),
    [rt],
  );
  const clearError = useCallback(() => actions.clearError(rt), [rt]);
  const resetStreamState = useCallback(() => resets.resetStreamState(rt), [rt]);

  return {
    apiRecoveryStatus: state.apiRecoveryStatus,
    apiRetry: state.apiRetry,
    messages: state.messages,
    isStreaming,
    streamingMessageId: state.streamingMessageId,
    error: state.error,
    authDiagnosis: state.authDiagnosis,
    addUserMessage,
    addCommandEcho,
    clearMessages,
    showMessages,
    loadMessages,
    prependOlderMessages,
    prependNativeEvents,
    appendMessage,
    updateMessage,
    retry,
    stop,
    reportSendError,
    clearError,
    resetStreamState,
    systemInit: state.systemInit,
    contextWindowUsage: state.contextWindowUsage,
  };
}
