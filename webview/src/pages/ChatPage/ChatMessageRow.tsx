import { memo } from 'react';
import { useTranslation } from '@/i18n';
import type { LoadedMessageDto } from '@/types';
import { ContentBlockType, type ToolUseBlockDto } from '@/dto/message/ContentBlockDto';
import { isStepTool } from './message-renderers/stepSummary';
import { isOnlyOwnedByPromptCard, usePromptOwnedToolId } from './message-renderers/ToolRenderers/common/promptOwned';
import { ConversationAnnotationButton } from '@/components/ConversationTools/ConversationAnnotationButton';
import { MessageBubble } from './MessageBubble';
import { SectionKeyContext } from './SectionFoldContext';
import { MessageViewport } from './performance/MessageViewport';
import { ledgerRecord } from './ledgerRecord';
import { StreamSafeErrorBoundary } from '@/components/StreamSafeErrorBoundary';

interface Props {
  message: LoadedMessageDto;
  sessionId: string | null;
  onRetry: (messageId: string) => void;
  enabled: boolean;
  /** A long chat skips the layout and paint of this row while it is far away. */
  skipDistant?: boolean;
  sectionKey?: string;
  /** A row inside a step card: no bookmark button and no room kept for one. */
  plain?: boolean;
  onDebugMessage: (message: LoadedMessageDto) => void;
}

/** What a row that failed to draw shows instead, so one bad entry never takes the chat with it. */
function RowFailure() {
  const { t } = useTranslation('common');
  return <p role="alert" className="py-1 text-xs text-text-secondary">{t('errorBoundary.messageFailed')}</p>;
}

/**
 * An unchanged historical entry skips viewport/annotation reconciliation on a
 * stream delta. The normal shallow comparison keeps every prop current; local
 * focus, selection, visibility and context subscriptions still update normally.
 */
export const ChatMessageRow = memo(function ChatMessageRow({
  message, sessionId, onRetry, enabled, skipDistant = false, sectionKey, plain = false, onDebugMessage,
}: Props) {
  // A reply that is only the question the open card asks has nothing left to
  // draw once the card is its one rendering: no row, rather than an empty one
  // with a time, a label and a bookmark beside nothing.
  const promptOwnedId = usePromptOwnedToolId();
  if (isOnlyOwnedByPromptCard(message, promptOwnedId)) return null;

  const head = sectionKey !== undefined;
  const body = message.message?.content;
  // A row that is nothing but a compact step is a step row, not a reply: it has
  // no bookmark button, so it keeps no room for one. That room (~28px) is what
  // made a lone step narrower than the same step inside a group card.
  const stepOnly = !plain && (
    message.nativeTool !== undefined
    || (Array.isArray(body) && body.length > 0
      && body.every(block => block.type === ContentBlockType.ToolUse && isStepTool((block as ToolUseBlockDto).name)))
  );
  const annotated = !plain && !stepOnly && (head || message.type === 'assistant');
  // Tool/reasoning cards own expansion and running-task state; retain them.
  // Completed plain replies can be recreated from their original message.
  const reclaim = !head && message.type === 'assistant' && !message.isStreaming && !message.isApiErrorMessage && (
    typeof body === 'string' || (Array.isArray(body) && body.every(block => block.type === 'text'))
  );
  const content = (
    <MessageViewport messageUuid={message.uuid} enabled={enabled} skipDistant={skipDistant} reclaim={reclaim}
      record={plain ? undefined : ledgerRecord(message)}
      onClick={head ? undefined : () => onDebugMessage(message)}>
      <div className={annotated ? 'group relative pe-7' : undefined}>
        <StreamSafeErrorBoundary renderKey={message.uuid ?? ''} resetKeys={[message]} fallback={<RowFailure />}>
          <MessageBubble message={message} onRetry={onRetry} />
        </StreamSafeErrorBoundary>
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
