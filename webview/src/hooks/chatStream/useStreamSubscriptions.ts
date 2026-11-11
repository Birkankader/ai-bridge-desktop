import { useEffect } from 'react';
import { MessageType } from '@/shared';
import {
  handleApiRecoveryStatus, handleAuthErrorDiagnosis, handleContextBudget, handleSendRecorded, handleServiceError,
  handleStreamEnd, handleTaskQueueChanged, handleUserMessageBroadcast,
} from './handlers/backendEvents';
import { handleCliEvent } from './handlers/cliEvent';
import { handleEngineEvent } from './handlers/engineEvent';
import { ownsPush } from './ownership';
import type { ChatStreamRuntime } from './runtime';
import type { ChatStreamBridge } from './types';

/**
 * Subscribe to backend events, once per `subscribe` function.
 *
 * bridge.subscribe is stable since it is useBridge's useCallback([], []).
 * The other callbacks are read through `rt.latest`, so they are excluded from the deps.
 *
 * Every push a session's turn makes goes through `ownsPush` first: the window can still be
 * subscribed to a chat it no longer shows, and that chat's reply, its end or its error must not land
 * in the chat on screen. `TASK_QUEUE_CHANGED` goes to every window and names its sessions itself.
 */
export function useStreamSubscriptions(rt: ChatStreamRuntime, subscribe: ChatStreamBridge['subscribe']): void {
  useEffect(() => {
    const own = (handle: (message: IPCMessage) => void) => (message: IPCMessage) => {
      if (ownsPush(rt, message.sessionId)) handle(message);
    };
    const unsubscribeRecoveryStatus = subscribe(MessageType.API_RECOVERY_STATUS, own(message => handleApiRecoveryStatus(rt, message)));
    const unsubscribeContextBudget = subscribe(MessageType.CONTEXT_BUDGET, own(message => handleContextBudget(rt, message)));
    const unsubscribeCliEvent = subscribe(MessageType.CLI_EVENT, own(message => handleCliEvent(rt, message)));
    const unsubscribeEngineEvent = subscribe(MessageType.ENGINE_EVENT, message => handleEngineEvent(rt, message));
    const unsubscribeServiceError = subscribe(MessageType.SERVICE_ERROR, own(message => handleServiceError(rt, message)));
    const unsubscribeAuthDiagnosis = subscribe(MessageType.AUTH_ERROR_DIAGNOSIS, own(message => handleAuthErrorDiagnosis(rt, message)));
    const unsubscribeQueue = subscribe(MessageType.TASK_QUEUE_CHANGED, message => handleTaskQueueChanged(rt, message));
    const unsubscribeUserBroadcast = subscribe(MessageType.USER_MESSAGE_BROADCAST, own(message => handleUserMessageBroadcast(rt, message)));
    const unsubscribeStreamEnd = subscribe(MessageType.STREAM_END, own(() => handleStreamEnd(rt)));
    const unsubscribeSendRecorded = subscribe(MessageType.SEND_RECORDED, own(message => handleSendRecorded(rt, message)));

    // Cleanup
    return () => {
      unsubscribeRecoveryStatus();
      unsubscribeContextBudget();
      unsubscribeCliEvent();
      unsubscribeEngineEvent();
      unsubscribeServiceError();
      unsubscribeAuthDiagnosis();
      unsubscribeUserBroadcast();
      unsubscribeQueue();
      unsubscribeStreamEnd();
      unsubscribeSendRecorded();
    };
  }, [rt, subscribe]);
}
