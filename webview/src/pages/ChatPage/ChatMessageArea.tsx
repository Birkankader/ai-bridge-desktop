import { useEffect, useMemo, useRef } from 'react';
import { MessageBubble } from './MessageBubble';
import { groupIntoSendSections } from './groupIntoSendSections';
import { foldApiRetries } from './foldApiRetries';
import { ProjectSelectorPage } from '@/pages/ProjectSelectorPage';
import { useSessionContext } from '../../contexts/SessionContext';
import { useChatStreamContext } from '../../contexts/ChatStreamContext';
import { StreamErrorBanner } from './StreamErrorBanner';
import './streaming.css';
import {StreamingIndicator} from "./StreamingIndicator/index.tsx";
import { RecoveryIndicator } from "./StreamingIndicator/RecoveryIndicator.tsx";
import { EmptyState } from './EmptyState';
import { isJetBrains } from '@/config/environment';
import { LoadedMessageDto, getTextContent } from '../../types';
import { LoadedMessageType } from '../../dto/common';
import { parseUserContent } from './message-renderers/utils/parseUserContent';
import { provideMessageText } from '@/components/ContextMenu/messageTextSource';
import { SectionFoldContext, SectionKeyContext } from './SectionFoldContext';
import { SendActionsContext } from './SendActionsContext';
import { useSendActions } from './useSendActions';
import { useSectionFold } from './useSectionFold';
import { CollapsedReplyNotice } from './CollapsedReplyNotice';
import { useTranslation } from '@/i18n';
import { MessageViewport } from './performance/MessageViewport';
import { useDeferredPageActivity } from './performance/usePageActivity';
import { useLowResourceMode } from './performance/useLowResourceMode';
import { useRetainedSnapshot } from './performance/useRetainedSnapshot';
import { useMessageNavigation } from './performance/useMessageNavigation';
import { ConversationAnnotationButton } from '@/components/ConversationTools/ConversationAnnotationButton';
import './performance/performance.css';

interface Props {
  isStreaming: boolean;
  mergedMessages: LoadedMessageDto[];
  hasMore: boolean;
  isLoadingMore: boolean;
  onLoadMore: () => void;
}

export function ChatMessageArea(props: Props) {
  const { t } = useTranslation('chat');
  const { isStreaming, mergedMessages: incomingMessages, hasMore, isLoadingMore, onLoadMore } = props;
  const { workingDirectory, currentSessionId } = useSessionContext();
  const lowResource = useLowResourceMode();
  const pageActive = useDeferredPageActivity();
  const admittedMessages = useMemo(() => incomingMessages.filter(message => message.deliveryState !== 'queued'), [incomingMessages]);
  const retainedMessages = useRetainedSnapshot(admittedMessages, lowResource && !pageActive, currentSessionId);
  // A network outage adds one error and one resume notice per attempt; show the run as one line.
  const mergedMessages = useMemo(() => foldApiRetries(retainedMessages), [retainedMessages]);
  const suspendDistantMessages = lowResource && mergedMessages.length >= 50;
  const { retry: onRetry, apiRecoveryStatus } = useChatStreamContext();
  // A pending automatic retry has ended its turn but not the user's task.
  const recovery = apiRecoveryStatus && apiRecoveryStatus.phase !== 'failed' ? apiRecoveryStatus : null;
  const containerRef = useRef<HTMLDivElement>(null);

  // Auto-scroll is driven by ChatPage's scroll/layout observer, which scrolls
  // the container directly — this component only renders the messages.

  // Above the early returns below: hooks cannot run conditionally.
  const sections = useMemo(() => groupIntoSendSections(mergedMessages), [mergedMessages]);
  const fold = useSectionFold();
  // Rewind and fork are answered from the whole transcript, so they are worked
  // out here and handed down rather than recomputed inside each send's menu.
  const sendActions = useSendActions(mergedMessages);
  useMessageNavigation({
    sessionId: currentSessionId, messages: mergedMessages, hasMore, isLoadingMore, onLoadMore,
    expandForMessage: uuid => {
      const section = sections.find(item => item.head?.uuid === uuid || item.body.some(message => message.uuid === uuid));
      if (section && fold.isCollapsed(section.key)) fold.toggle(section.key);
    },
  });

  // "Copy message" in the context menu copies what was written, not what the page drew.
  useEffect(() => provideMessageText(uuid => {
    const message = mergedMessages.find(item => item.uuid === uuid);
    if (!message) return null;
    const raw = getTextContent(message);
    const text = message.type === LoadedMessageType.User ? parseUserContent(raw).text : raw;
    return text.trim() ? text.trim() : null;
  }), [mergedMessages]);

  const isEmpty = mergedMessages.length === 0;

  // No working directory: show ProjectSelector or loading
  if (!workingDirectory) {
    // In JetBrains JCEF workingDir is always provided, so this branch is never reached (defensive)
    if (isJetBrains()) {
      return (
        <div className="h-full flex items-center justify-center">
          <p className="text-text-tertiary text-sm">{t('chatMessageArea.loadingWorkingDirectory')}</p>
        </div>
      );
    }
    return <ProjectSelectorPage />;
  }

  // Empty state: no messages yet
  if (isEmpty) {
    return <EmptyState />;
  }

  // Render messages with widgets
  return (
    <div ref={containerRef} className="flex-1 text-xs">
      {(isLoadingMore || hasMore) && (
        <div className="flex justify-center py-4">
          {isLoadingMore ? (
            <span className="inline-flex items-center gap-2 text-xs text-text-tertiary">
              <span className="w-3.5 h-3.5 border-2 border-border-default border-t-text-secondary rounded-full animate-spin" />
              {t('chatMessageArea.loadingEarlierMessages')}
            </span>
          ) : (
            <button
              onClick={onLoadMore}
              className="px-4 py-1.5 bg-surface-raised border border-border-default rounded-full text-xs font-medium text-text-secondary hover:bg-surface-hover hover:text-text-primary transition-colors duration-200 shadow-sm"
            >
              {t('chatMessageArea.loadOlderMessages')}
            </button>
          )}
        </div>
      )}
      {/*
        Clicking a bubble prints the entry behind it. This ships to production
        on purpose and stays: the CLI's own JSONL entries are what this whole UI
        renders, and being able to open the console on a real conversation and
        read the exact entry — beside its neighbours, at its index — is how we
        answer "what did Claude Code actually send here?" without a repro
        harness. Bug reports get diagnosed from it too.

        It is not debug residue. Do not remove it.
      */}
      {/*
        Collapsing a reply is per-section state, and the control that toggles it
        sits inside the send's own bubble — several memoised layers below this
        list. The provider is what lets the two find each other; see
        `SectionFoldContext`.
      */}
      <SectionFoldContext.Provider value={fold}>
      <SendActionsContext.Provider value={sendActions}>
      {sections.map(section => (
        /*
          `data-send-section` is how the fold measures this section's reply
          before dropping it — see `useSectionFold`. It has to be an attribute
          rather than a ref because the two controls that collapse a section
          (the gutter arrow and the ⋮ menu) sit several memoised layers below
          this list and reach the fold only through context.
        */
        <div key={section.key} data-send-section={section.key}>
          {/* User prompts stay in the transcript and scroll away with their replies. */}
          {section.head && (
            <div data-user-prompt className="group"
              onClick={() => {
                console.log(section.head, mergedMessages.indexOf(section.head!), mergedMessages); // NEVER REMOVE THIS LINE
              }}
            >
              {/*
                Only the head carries a section key, so only the head draws the
                collapse menu. The body holds `type: "user"` entries too — every
                unmerged tool result is one — and they reach the same renderer.
              */}
              <SectionKeyContext.Provider value={section.key}>
                <MessageViewport messageUuid={section.head.uuid} enabled={false}>
                  <div className="relative pe-7">
                    <MessageBubble message={section.head} onRetry={onRetry} />
                    {currentSessionId && section.head.uuid && <span className="absolute end-0 top-1">
                      <ConversationAnnotationButton sessionId={currentSessionId} messageUuid={section.head.uuid} />
                    </span>}
                  </div>
                </MessageViewport>
              </SectionKeyContext.Provider>
            </div>
          )}
          {/*
            A collapsed section hides its reply with CSS and keeps it mounted.

            That is what lets the notice say how many messages are hidden and
            stay right about it: the bullets are still in the document, so they
            can be counted at any moment — including while the reply is still
            streaming into a section that is already folded. Dropping the body
            from the tree leaves nothing to count, and a number captured at the
            moment of folding drifts away from the reply behind it.

            `display: none` costs the layout and paint of the hidden subtree,
            which is the part that makes scrolling a long session expensive.
            What it keeps alive is React reconciliation over entries nobody is
            looking at, and that is the price of the count being true.

            A section with no head is never collapsible: it has no control to
            fold it with, so its `isCollapsed` can only ever be false.

            `body.length` gates the notice. An empty body has certainly nothing
            to fold, which is all that test claims — the converse does not hold,
            since plenty of entries draw nothing.
          */}
          <div data-section-body style={{ display: fold.isCollapsed(section.key) ? 'none' : undefined }}>
            {section.body.map(message => (
              <MessageViewport key={message.uuid} messageUuid={message.uuid}
                enabled={suspendDistantMessages && !fold.isCollapsed(section.key)} onClick={() => {
                console.log(message, mergedMessages.indexOf(message), mergedMessages); // NEVER REMOVE THIS LINE
              }}>
                <div className={message.type === 'assistant' ? 'relative pe-7' : undefined}>
                  <MessageBubble message={message} onRetry={onRetry} />
                  {currentSessionId && message.uuid && message.type === 'assistant' && <span className="absolute end-0 top-1">
                    <ConversationAnnotationButton sessionId={currentSessionId} messageUuid={message.uuid} />
                  </span>}
                </div>
              </MessageViewport>
            ))}
          </div>
          {fold.isCollapsed(section.key) && section.body.length > 0 && (
            <CollapsedReplyNotice
              sectionKey={section.key}
              onExpand={() => fold.toggle(section.key)}
            />
          )}
        </div>
      ))}
      </SendActionsContext.Provider>
      </SectionFoldContext.Provider>
      {isStreaming
        ? <StreamingIndicator lowResource={lowResource}
            label={recovery?.phase === 'compacting' ? t('apiRecovery.compacting') : undefined} />
        : recovery && <RecoveryIndicator status={recovery} lowResource={lowResource} />}
      <StreamErrorBanner />
    </div>
  );
}
