import { ContentBlockType } from '@/dto/message/ContentBlockDto';
import type { AnyContentBlockDto, ImageBlockDto, ImageSourceDto, TextBlockDto } from '@/dto/message/ContentBlockDto';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import {
  ContextType, getTextContent, isImageAttachment, isTeamAttachment, LoadedMessageDto,
  type Attachment, type Context, type FileAttachment, type FolderAttachment,
} from '@/types';
import { MessageType, type EngineEventEnvelope } from '@/shared';
import { generateMessageId, mergeOlderMessages } from './messageList';
import { prependNativeHistory } from './nativeProjection';
import { endStreaming, startStreaming } from './resets';
import { appendMessage, type ChatStreamRuntime } from './runtime';
import { asMessage, isAsRead, markAsRead } from './transcripts';
import type { ContextWindowUsage } from './types';
import { restoredContextUsage } from './usage';

/**
 * addUserMessage - local state manipulation only (no bridge.send).
 * `isStreaming` is the value the calling render saw.
 */
export function addUserMessage(
  rt: ChatStreamRuntime,
  isStreaming: boolean,
  content: string,
  context?: Context[],
  attachments?: Attachment[],
  queueOnly = false,
): string | undefined {
  const { streamingMessageIdRef, controlRequestPendingRef, optimisticTurnUserIdRef } = rt.refs;
  if (!content.trim() && (!attachments || attachments.length === 0)) return;

  rt.set.setError(null);
  rt.set.setAuthDiagnosis(null);

  // Convert file/folder attachments into context. A team is not a file: the core's
  // record of the turn names it in the message.
  const fileContexts: Context[] = (attachments ?? [])
    .filter(att => !isImageAttachment(att) && !isTeamAttachment(att))
    .map(att => ({
      type: ContextType.File,
      path: (att as FileAttachment | FolderAttachment).absolutePath,
      content: att.displayLabel,
    }));
  const allContexts = [...(context ?? []), ...fileContexts];

  // Convert only images into ImageBlockDto
  // The isContentBlockArray() type guard is duck-typed, so plain objects pass too.
  // The ImageAttachments component only reads properties, so plain objects suffice.
  let messageContent: string | AnyContentBlockDto[];
  const imageAttachments = (attachments ?? []).filter(isImageAttachment);
  if (imageAttachments.length > 0) {
    const blocks: AnyContentBlockDto[] = [];
    if (content.trim()) {
      blocks.push({ type: ContentBlockType.Text, text: content.trim() } as TextBlockDto);
    }
    for (const att of imageAttachments) {
      blocks.push({
        type: ContentBlockType.Image,
        source: {
          type: 'base64',
          media_type: att.mimeType,
          data: att.base64,
        } as ImageSourceDto,
      } as ImageBlockDto);
    }
    messageContent = blocks;
  } else {
    messageContent = content.trim();
  }

  // Create user message in JSONL structure
  const userMessage: LoadedMessageDto = {
    type: LoadedMessageType.User,
    uuid: generateMessageId(),
    timestamp: new Date().toISOString(),
    message: { role: MessageRole.User, content: messageContent },
    context: allContexts,
    ...(queueOnly || ((isStreaming || streamingMessageIdRef.current !== null) && !controlRequestPendingRef.current)
      ? { deliveryState: 'queued' as const } : {}),
  };
  appendMessage(rt, userMessage, true);

  // While streaming, only add the user message (skip creating the assistant placeholder).
  // Sending to the backend is ChatStreamContext's job.
  // A pending control_request command is the exception: it spins without a
  // placeholder of its own, so a real turn started underneath it still needs
  // one — otherwise the reply would have nowhere to stream (#270).
  // A second send can arrive before React commits isStreaming. The active
  // placeholder ref is set synchronously, so never leave an orphan spinner.
  if (queueOnly || ((isStreaming || streamingMessageIdRef.current !== null) && !controlRequestPendingRef.current)) {
    return userMessage.uuid;
  }

  // Create assistant placeholder
  const assistantMessageId = generateMessageId();
  const assistantMessage: LoadedMessageDto = {
    type: LoadedMessageType.Assistant,
    uuid: assistantMessageId,
    timestamp: new Date().toISOString(),
    message: { role: MessageRole.Assistant, content: [] },
    isStreaming: true,
  };
  appendMessage(rt, assistantMessage, true);
  optimisticTurnUserIdRef.current = userMessage.uuid!;
  startStreaming(rt, assistantMessageId);

  return userMessage.uuid;
}

/**
 * Echo a command run over `control_request`, and show it working.
 *
 * This is `addUserMessage` minus the assistant placeholder. Both show the
 * command and both spin while the CLI works, but they end differently: a
 * normal turn ends on the `result` event, which a control_request never
 * emits — it is answered once by a `control_response` instead. So the
 * placeholder is created without an id to end on `result`, and the
 * control_response handler is what stops the spinner (#270). Wiring it to
 * `result` is what left it spinning forever.
 */
export function addCommandEcho(rt: ChatStreamRuntime, content: string): void {
  const trimmed = content.trim();
  if (!trimmed) return;
  appendMessage(rt, {
    type: LoadedMessageType.User,
    uuid: generateMessageId(),
    timestamp: new Date().toISOString(),
    message: { role: MessageRole.User, content: trimmed } as LoadedMessageDto['message'],
  }, true);
  // Spin until the control_response lands. Nothing streams into this message,
  // so it stays an empty "working" row and is replaced by the answer.
  rt.set.setIsStreaming(true);
  rt.refs.controlRequestPendingRef.current = true;
}

// Clear messages
export function clearMessages(rt: ChatStreamRuntime): void {
  const { setMessages, setContextWindowUsage, setError, setAuthDiagnosis } = rt.set;
  setMessages([]);
  setContextWindowUsage(null);
  setError(null);
  setAuthDiagnosis(null);
}

/** The transcript this window kept of the chat now shown, in place of the one before it. */
export function showMessages(rt: ChatStreamRuntime, messages: LoadedMessageDto[], usage: ContextWindowUsage | null): void {
  clearMessages(rt);
  rt.set.setMessages(messages);
  rt.set.setContextWindowUsage(usage);
}

// Load messages from raw JSONL entries.
// LoadedMessageDto's @Type/@Transform decorators handle nested transformation automatically.
// A list that was loaded before is shown as it is, so nothing on the page is drawn again.
export function loadMessages(rt: ChatStreamRuntime, msgs: LoadedMessageDto[]): void {
  const { setMessages, setContextWindowUsage, setError, setAuthDiagnosis } = rt.set;
  const convertedMessages = isAsRead(msgs) ? msgs : markAsRead(msgs.map(asMessage));

  setMessages(convertedMessages);
  setContextWindowUsage(null);
  setError(null);
  setAuthDiagnosis(null);
  console.log('[useChatStream] Loaded messages:', convertedMessages.length);

  // Restore usage from the last assistant message
  const restored = restoredContextUsage(convertedMessages);
  if (restored) setContextWindowUsage(restored);
}

export function prependOlderMessages(rt: ChatStreamRuntime, msgs: LoadedMessageDto[]): void {
  const convertedMessages = msgs.map(asMessage);
  rt.set.setMessages(prev => stillAsRead(prev, mergeOlderMessages(prev, convertedMessages)));
}

export function prependNativeEvents(rt: ChatStreamRuntime, sessionId: string, older: EngineEventEnvelope[]): void {
  rt.set.setMessages(prev => stillAsRead(prev, prependNativeHistory(prev, sessionId, older)));
}

/** An older page in front of a list that holds only what was read leaves it one. */
function stillAsRead(before: LoadedMessageDto[], next: LoadedMessageDto[]): LoadedMessageDto[] {
  return isAsRead(before) ? markAsRead(next) : next;
}

/**
 * Retry. Reads the messages and the bridge's send through refs: depending on
 * them would make a new retry on every streamed frame, and ChatStreamContext
 * passes it to every consumer. `isStreaming` is the value the calling render saw.
 */
export function retry(rt: ChatStreamRuntime, isStreaming: boolean, messageId: string): void {
  const messages = rt.latest.messagesRef.current;
  const messageIndex = messages.findIndex(m => m.uuid === messageId);
  if (messageIndex === -1) return;

  // Find the last user message before this message
  let userMessage: LoadedMessageDto | null = null;
  for (let i = messageIndex; i >= 0; i--) {
    if (messages[i].type === LoadedMessageType.User) {
      userMessage = messages[i];
      break;
    }
  }

  if (userMessage) {
    // Remove messages from the failed one onwards
    rt.set.setMessages(prev => prev.slice(0, messageIndex));
    // Re-add user message and trigger send
    const content = getTextContent(userMessage);
    addUserMessage(rt, isStreaming, content, userMessage.context);
    // Also send via bridge
    rt.latest.bridgeSendRef.current(MessageType.SEND_MESSAGE, {
      content,
      context: userMessage.context || [],
    }).catch((err) => {
      console.error('[useChatStream] Error retrying message:', err);
      rt.set.setError(err);
      endStreaming(rt);
    });
  }
}

// Stop
export function stop(rt: ChatStreamRuntime): void {
  endStreaming(rt);
}

export function reportSendError(rt: ChatStreamRuntime, sendError: Error, userMessageId?: string, discard = false): void {
  // A refused Regenerate or Edit and resend is told once by the sender's own toast, and its optimistic
  // copy of the message goes away (the original is still in the chat): nothing else is shown.
  if (!discard) {
    rt.set.setError(sendError);
    rt.set.setAuthDiagnosis(null);
  }
  if (discard) {
    // No optimistic row exists for a send of images alone, and nothing else is shown either.
    if (userMessageId) {
      rt.set.setMessages(prev => prev.filter(message => message.uuid !== userMessageId));
      if (rt.refs.optimisticTurnUserIdRef.current === userMessageId) endStreaming(rt);
    }
    return;
  }
  // Rejecting a follow-up must not end the turn that already owns the stream.
  if (userMessageId && rt.refs.optimisticTurnUserIdRef.current !== userMessageId) {
    rt.set.setMessages(prev => prev.filter(message => message.uuid !== userMessageId));
    return;
  }
  rt.latest.onErrorRef.current?.(sendError);
  endStreaming(rt);
}

export function clearError(rt: ChatStreamRuntime): void {
  rt.set.setError(null);
  rt.set.setAuthDiagnosis(null);
}
