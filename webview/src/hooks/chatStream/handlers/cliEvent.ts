import type { ControlResponseEvent } from '@/hooks/controlRequestResult';
import type {
  CliAssistantEvent, CliEventPayload, CliProgressEvent, CliResultEvent, CliStreamEvent, CliSystemEvent, CliUserEvent,
} from '@/types/cli-events';
import { showApiRetry, type ChatStreamRuntime } from '../runtime';
import type { UseChatStreamOptions } from '../types';
import { handleAssistantEvent } from './assistantEvent';
import { handleControlResponse } from './controlResponse';
import { handleProgressEvent } from './progressEvent';
import { handleResultEvent } from './resultEvent';
import { handleStreamEvent } from './streamEvent';
import { handleSystemEvent } from './systemEvent';
import { handleUserEvent } from './userEvent';

/**
 * CLI_EVENT handler — the backend forwards all CLI events through this one channel.
 * Each kind goes to its own handler; the payload is passed on as received.
 *
 * `onToolUseStart` is the callback the subscription captured when it was set up.
 */
export function handleCliEvent(
  rt: ChatStreamRuntime,
  message: IPCMessage,
  onToolUseStart: UseChatStreamOptions['onToolUseStart'],
): void {
  const cliEvent = message.payload as CliEventPayload | undefined;
  if (!cliEvent) return;

  const eventType = cliEvent.type;

  // ── system/api_retry ──
  // The CLI retries a failed request itself and says only this about it.
  // Anything else that arrives means a request got through.
  if (eventType === 'system' && cliEvent.subtype === 'api_retry') {
    const now = Date.now();
    showApiRetry(rt, { event: cliEvent, receivedAt: now, since: rt.refs.apiRetryRef.current?.since ?? now });
  } else if (eventType !== 'system') {
    showApiRetry(rt, null);
  }

  if (eventType === 'control_response') {
    handleControlResponse(rt, cliEvent as ControlResponseEvent);
    return;
  }
  if (eventType === 'system') {
    handleSystemEvent(rt, cliEvent as CliSystemEvent);
    return;
  }
  if (eventType === 'stream_event') {
    handleStreamEvent(rt, cliEvent as CliStreamEvent, onToolUseStart);
    return;
  }
  if (eventType === 'assistant') {
    handleAssistantEvent(rt, cliEvent as CliAssistantEvent);
    return;
  }
  if (eventType === 'result') {
    handleResultEvent(rt, cliEvent as CliResultEvent);
    return;
  }
  if (eventType === 'progress') {
    handleProgressEvent(rt, cliEvent as CliProgressEvent);
    return;
  }
  if (eventType === 'user') {
    handleUserEvent(rt, cliEvent as CliUserEvent);
    return;
  }

  // ── Unsupported type — avoid crashing ──
  console.log('[useChatStream] Unhandled CLI_EVENT type:', eventType, cliEvent);
}
