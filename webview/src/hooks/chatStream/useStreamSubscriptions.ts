import { useEffect } from 'react';
import { MessageType } from '@/shared';
import {
  handleApiRecoveryStatus, handleAuthErrorDiagnosis, handleContextBudget, handleSendRecorded, handleServiceError,
  handleStreamEnd, handleTaskQueueChanged, handleUserMessageBroadcast,
} from './handlers/backendEvents';
import { handleCliEvent } from './handlers/cliEvent';
import type { ChatStreamRuntime } from './runtime';
import type { ChatStreamBridge, UseChatStreamOptions } from './types';

/**
 * Subscribe to backend events, once per `subscribe` function.
 *
 * bridge.subscribe is stable since it is useBridge's useCallback([], []).
 * The other callbacks are read through `rt.latest`, so they are excluded from the deps.
 */
export function useStreamSubscriptions(
  rt: ChatStreamRuntime,
  subscribe: ChatStreamBridge['subscribe'],
  onToolUseStart: UseChatStreamOptions['onToolUseStart'],
): void {
  useEffect(() => {
    const unsubscribeRecoveryStatus = subscribe(MessageType.API_RECOVERY_STATUS, message => handleApiRecoveryStatus(rt, message));
    const unsubscribeContextBudget = subscribe(MessageType.CONTEXT_BUDGET, message => handleContextBudget(rt, message));
    const unsubscribeCliEvent = subscribe(MessageType.CLI_EVENT, message => handleCliEvent(rt, message, onToolUseStart));
    const unsubscribeServiceError = subscribe(MessageType.SERVICE_ERROR, message => handleServiceError(rt, message));
    const unsubscribeAuthDiagnosis = subscribe(MessageType.AUTH_ERROR_DIAGNOSIS, message => handleAuthErrorDiagnosis(rt, message));
    const unsubscribeQueue = subscribe(MessageType.TASK_QUEUE_CHANGED, message => handleTaskQueueChanged(rt, message));
    const unsubscribeUserBroadcast = subscribe(MessageType.USER_MESSAGE_BROADCAST, message => handleUserMessageBroadcast(rt, message));
    const unsubscribeStreamEnd = subscribe(MessageType.STREAM_END, () => handleStreamEnd(rt));
    const unsubscribeSendRecorded = subscribe(MessageType.SEND_RECORDED, message => handleSendRecorded(rt, message));

    // Cleanup
    return () => {
      unsubscribeRecoveryStatus();
      unsubscribeContextBudget();
      unsubscribeCliEvent();
      unsubscribeServiceError();
      unsubscribeAuthDiagnosis();
      unsubscribeUserBroadcast();
      unsubscribeQueue();
      unsubscribeStreamEnd();
      unsubscribeSendRecorded();
    };
  // onToolUseStart is left out on purpose for now: the CLI_EVENT handler keeps
  // the one this effect saw (the stale closure M5 phase 3 fixes).
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [rt, subscribe]);
}
