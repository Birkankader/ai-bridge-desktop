import { memo } from 'react';
import type { LoadedMessageDto } from '@/types';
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
  onDebugMessage: (message: LoadedMessageDto) => void;
}

/**
 * An unchanged historical entry skips viewport/annotation reconciliation on a
 * stream delta. The normal shallow comparison keeps every prop current; local
 * focus, selection, visibility and context subscriptions still update normally.
 */
export const ChatMessageRow = memo(function ChatMessageRow({
  message, sessionId, onRetry, enabled, sectionKey, onDebugMessage,
}: Props) {
  const head = sectionKey !== undefined;
  const annotated = head || message.type === 'assistant';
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
