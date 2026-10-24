import { LoadedMessageType } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';
import type { CliAssistantEvent, CliProgressEvent, CliUserEvent } from '@/types/cli-events';
import { generateMessageId } from '../messageList';
import { appendMessage, type ChatStreamRuntime } from '../runtime';

/** The sub-agent API message an agent_progress entry carries, as the CLI sent it. */
type AgentProgressMessage = NonNullable<LoadedMessageDto['data']>['message']['message'];

/** ── progress ── */
export function handleProgressEvent(rt: ChatStreamRuntime, cliEvent: CliProgressEvent): void {
  const progressEntry: LoadedMessageDto = {
    type: LoadedMessageType.Progress,
    uuid: cliEvent.uuid || generateMessageId(),
    parentToolUseID: cliEvent.parentToolUseID,
    data: cliEvent.data,
    timestamp: cliEvent.timestamp ?? new Date().toISOString(),
  };
  appendMessage(rt, progressEntry);
}

/**
 * A sub-agent's `assistant` or `user` event as a progress entry
 * (same shape as history load).
 */
export function toAgentProgressEntry(
  cliEvent: CliAssistantEvent | CliUserEvent,
  parentToolUseId: string,
): LoadedMessageDto {
  return {
    type: LoadedMessageType.Progress,
    uuid: cliEvent.uuid || generateMessageId(),
    parentToolUseID: parentToolUseId,
    data: {
      type: 'agent_progress',
      message: {
        type: cliEvent.type,
        message: cliEvent.message as AgentProgressMessage,
        uuid: cliEvent.uuid,
        timestamp: cliEvent.timestamp,
      },
    },
    timestamp: cliEvent.timestamp ?? new Date().toISOString(),
  };
}
