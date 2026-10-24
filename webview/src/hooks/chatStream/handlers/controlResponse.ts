import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { parseControlRequestResult, type ControlResponseEvent } from '@/hooks/controlRequestResult';
import type { LoadedMessageDto } from '@/types';
import { generateMessageId } from '../messageList';
import { appendMessage, type ChatStreamRuntime } from '../runtime';

/**
 * ── control_response ──
 * Answers to the slash commands the CLI only accepts as a control_request
 * (`/reload-plugins`, `/btw` — #270). The CLI replies with structured data
 * instead of the report a terminal user would see, so render it as an
 * ordinary assistant turn. Responses to anyone else's control traffic
 * (permission prompts and the like) are matched out by request id.
 */
export function handleControlResponse(rt: ChatStreamRuntime, cliEvent: ControlResponseEvent): void {
  const result = parseControlRequestResult(cliEvent);
  if (result) {
    appendMessage(rt, {
      type: LoadedMessageType.Assistant,
      uuid: generateMessageId(),
      timestamp: new Date().toISOString(),
      message: {
        role: MessageRole.Assistant,
        content: [{ type: ContentBlockType.Text, text: result.text }],
      } as LoadedMessageDto['message'],
      isStreaming: false,
    }, true);
    // The answer is in — this is the end of a control_request command, so
    // stop the spinner here. No `result` event is coming to do it.
    rt.refs.controlRequestPendingRef.current = false;
    rt.set.setIsStreaming(false);
    rt.latest.onControlRequestResultRef.current?.(result);
  }
}
