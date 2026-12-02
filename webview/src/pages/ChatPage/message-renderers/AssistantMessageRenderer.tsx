import React from 'react';
import { LoadedMessageDto, isContentBlockArray, isAuthErrorMessage, isLimitErrorMessage } from '../../../types';
import { ToolUseBlockDto, ThinkingBlockDto, ContentBlockType } from '../../../dto/message/ContentBlockDto';
import { StreamingMessage } from '../StreamingMessage';
import { ToolRenderer } from './ToolRenderer';
import { AuthErrorRenderer } from './AuthErrorRenderer';
import { LimitReachedRenderer } from './LimitReachedRenderer';
import { ApiErrorRenderer } from './ApiErrorRenderer';
import { mergeAdjacentTextBlocks } from './mergeAdjacentTextBlocks';
import {ThinkingStreamingMessage} from "@/pages/ChatPage/ThinkingStreamingMessage.tsx";
import { parseContextUsage } from '@/utils/parseContextUsage';
import { ContextUsageCard } from './components/ContextUsageCard';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';
import { useTranslation } from '@/i18n';
import { EntryFrame } from '../EntryFrame';
import { useInStepGroup } from './ToolRenderers/common/stepContext';
import { isStepTool } from './stepSummary';
import { NativeToolCard } from './NativeToolCard';
import { CanvasDocumentCard } from './CanvasDocumentCard';
import { canvasCardFacts } from './canvasCard';
import { SWITCH_MODEL_EVENT } from '@/pages/ChatPage/ModelSwitchOverlay';
import { Button } from '@/components/Button';

/** Claude's prose: the reading face, at the brief's 15px. */
const PROSE_CLASS = 'streaming-message--prose text-text-primary text-heading';

interface AssistantMessageRendererProps {
  message: LoadedMessageDto;
  onRetry?: (messageId: string) => void;
}

export const AssistantMessageRenderer: React.FC<AssistantMessageRendererProps> = ({
  message,
}) => {
  const harness = useChatHarness();
  const { t } = useTranslation('chat');
  const inStepGroup = useInStepGroup();
  if (message.nativeTool) {
    // Its plan is drawn by NativePlanNotice instead; the journal entry stays.
    if (message.nativeTool.name === 'update_plan') return null;
    // A document the agent wrote on the canvas is shown as that document, with the way to open it.
    const canvas = canvasCardFacts(message.nativeTool);
    if (canvas) {
      return inStepGroup ? <CanvasDocumentCard facts={canvas} /> : (
        <EntryFrame label={agentName(harness)}><CanvasDocumentCard facts={canvas} /></EntryFrame>
      );
    }
    const card = <NativeToolCard tool={message.nativeTool} timestamp={message.timestamp} sessionId={message.sessionId} />;
    // A member of a step card: the card is the entry for the whole run.
    return inStepGroup ? card : (
      <EntryFrame label={agentName(harness)}>{card}</EntryFrame>
    );
  }
  const content = message.message?.content;
  // A failed native turn keeps its exact error text and offers the only sensible next step:
  // choosing another model or profile. There is no automatic provider fallback.
  if (message.runtimeId === 'native' && message.uuid?.startsWith('native-error:')) {
    return (
      <div className="my-3 flex flex-wrap items-start gap-x-3 gap-y-2 rounded-lg border border-border-default/50 bg-surface-hover px-4 py-3 text-label text-text-secondary">
        <p className="min-w-0 flex-1 basis-64 whitespace-pre-wrap break-words">{typeof content === 'string' ? content : ''}</p>
        <Button variant="line" size="sm" className="shrink-0"
          onClick={() => window.dispatchEvent(new CustomEvent(SWITCH_MODEL_EVENT))}
        >
          {t('native.switchModelAction')}
        </Button>
      </div>
    );
  }
  // Merge adjacent text blocks so a single logical block streamed as multiple
  // text blocks renders as one markdown document (issue #155). Non-text blocks
  // (tool_use/thinking) stay as boundaries, preserving legitimate splits.
  const blocks = mergeAdjacentTextBlocks(isContentBlockArray(content) ? content : []);
  const hasContent = blocks.length > 0 || typeof content === 'string';

  // Skip rendering if message has no meaningful content (e.g. interrupted empty responses)
  if (!message.isStreaming) {
    const isEmpty = typeof content === 'string'
      ? content.trim() === ''
      : blocks.every(block => {
          if (block.type === ContentBlockType.Text) return block.text.trim() === '';
          if (block.type === ContentBlockType.Thinking) return !(block as ThinkingBlockDto).thinking?.trim();
          return false;
        });
    if (isEmpty) return null;
  }

  // Auth-failure entry gets its own one-line renderer (error text + inline login CTA).
  if (!message.isStreaming && isAuthErrorMessage(message)) {
    return <AuthErrorRenderer message={message} />;
  }

  // Usage-limit notice gets its own renderer with the auto-resume action inline
  // to the right of the text (spec: button next to the message, not a banner).
  if (!message.isStreaming && isLimitErrorMessage(message)) {
    return <LimitReachedRenderer message={message} />;
  }

  // Every other API failure the CLI reports as a synthetic assistant entry.
  // Only a text-only entry: one that also carries reply blocks must keep them visible.
  if (!message.isStreaming && message.isApiErrorMessage &&
    (typeof content === 'string' || blocks.every(block => block.type === ContentBlockType.Text))) {
    return <ApiErrorRenderer message={message} />;
  }

  const reply = (
      <div className="workbench-assistant-message">
        {hasContent ? (
            <>
              {typeof content === 'string' ? (
                  <StreamingMessage
                      content={content}
                      isStreaming={message.isStreaming ?? false}
                      className={PROSE_CLASS}
                      message={message}
                  />
              ) : (
                  blocks.map((block, index) => {
                    if (block.type === ContentBlockType.Thinking) {
                      const thinkingBlock = block as ThinkingBlockDto;
                      return (
                          <ThinkingStreamingMessage
                              key={`${message.uuid}-thinking-${index}`}
                              thinking={thinkingBlock.thinking}
                              isStreaming={message.isStreaming ?? false}
                              estimatedTokens={thinkingBlock.estimatedTokens}
                              durationMillis={thinkingBlock.durationMillis}
                              className="text-text-primary text-body leading-relaxed"
                              message={message}
                          />
                      );
                    }
                    if (block.type === ContentBlockType.Text) {
                      // `/context` reports arrive as markdown; once fully streamed,
                      // render them as the native TUI usage grid. Streaming/partial
                      // text or non-context markdown falls back to plain markdown.
                      const contextUsage = message.isStreaming
                          ? null
                          : parseContextUsage(block.text);
                      if (contextUsage) {
                        return (
                            <ContextUsageCard
                                key={`${message.uuid}-context-${index}`}
                                data={contextUsage}
                                rawMarkdown={block.text}
                            />
                        );
                      }
                      return (
                          <StreamingMessage
                              key={`${message.uuid}-text-${index}`}
                              content={block.text}
                              isStreaming={message.isStreaming ?? false}
                              className={PROSE_CLASS}
                              message={message}
                          />
                      );
                    }
                    if (block.type === ContentBlockType.ToolUse) {
                      return (
                          <ToolRenderer
                              key={(block as ToolUseBlockDto).id}
                              toolUse={block as ToolUseBlockDto}
                              message={message}
                          />
                      );
                    }
                    return null;
                  })
              )}
            </>
        ) : null}

        {/*{message.context && <ContextPills context={message.context} />}*/}
      </div>
  );

  // A member of a step card: the card is the entry for the whole run.
  if (inStepGroup || !hasContent) return reply;

  // "N steps" counts the compact lines of a run. A lone step is its own row, so
  // its label says who did it; "1 step" around the only call is noise. A tool
  // that keeps its full card (a question to answer, a plan) is not a step either.
  const toolOnly = blocks.length > 1 && blocks.every(
    block => block.type === ContentBlockType.ToolUse && isStepTool((block as ToolUseBlockDto).name),
  );
  return (
    <EntryFrame
      label={toolOnly ? t('entry.steps', { count: blocks.length }) : agentName(harness)}
    >
      {reply}
    </EntryFrame>
  );
};
