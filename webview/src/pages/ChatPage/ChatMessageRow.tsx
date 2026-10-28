import { memo } from 'react';
import type { LoadedMessageDto } from '@/types';
import { isOnlyOwnedByPromptCard, usePromptOwnedToolId } from './message-renderers/ToolRenderers/common/promptOwned';
import { ConversationAnnotationButton } from '@/components/ConversationTools/ConversationAnnotationButton';
import { MessageBubble } from './MessageBubble';
import { SectionKeyContext } from './SectionFoldContext';
import { MessageViewport } from './performance/MessageViewport';

interface Props {
  message: LoadedMessageDto;
  sessionId: string | null;
  onRetry: (messageId: string) => void;
  enabled: boolean;
  sectionKey?: string;
  /** A row inside a step card: no bookmark button and no room kept for one. */
  plain?: boolean;
  onDebugMessage: (message: LoadedMessageDto) => void;
}

/**
 * An unchanged historical entry skips viewport/annotation reconciliation on a
 * stream delta. The normal shallow comparison keeps every prop current; local
 * focus, selection, visibility and context subscriptions still update normally.
 */
export const ChatMessageRow = memo(function ChatMessageRow({
  message, sessionId, onRetry, enabled, sectionKey, plain = false, onDebugMessage,
}: Props) {
  // A reply that is only the question the open card asks has nothing left to
  // draw once the card is its one rendering: no row, rather than an empty one
  // with a time, a label and a bookmark beside nothing.
  const promptOwnedId = usePromptOwnedToolId();
  if (isOnlyOwnedByPromptCard(message, promptOwnedId)) return null;

  const head = sectionKey !== undefined;
  const annotated = !plain && (head || message.type === 'assistant');
  const body = message.message?.content;
  // Tool/reasoning cards own expansion and running-task state; retain them.
  // Completed plain replies can be recreated from their original message.
  const reclaim = !head && message.type === 'assistant' && !message.isStreaming && !message.isApiErrorMessage && (
    typeof body === 'string' || (Array.isArray(body) && body.every(block => block.type === 'text'))
  );
  const content = (
    <MessageViewport messageUuid={message.uuid} enabled={enabled} reclaim={reclaim}
      onClick={head ? undefined : () => onDebugMessage(message)}>
      <div className={annotated ? 'relative pe-7' : undefined}>
        <MessageBubble message={message} onRetry={onRetry} />
        {sessionId && message.uuid && annotated && <span className="absolute end-0 top-1">
          <ConversationAnnotationButton sessionId={sessionId} messageUuid={message.uuid} />
        </span>}
      </div>
    </MessageViewport>
  );

  if (!head) return content;
  return (
    <div data-user-prompt className="group" onClick={() => onDebugMessage(message)}>
      {/* Only section heads expose send actions; unmerged tool results do not. */}
      <SectionKeyContext.Provider value={sectionKey}>{content}</SectionKeyContext.Provider>
    </div>
  );
});
