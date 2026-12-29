import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { ChatMessageRow } from './ChatMessageRow';
import { groupIntoSendSections } from './groupIntoSendSections';
import { foldApiRetries } from './foldApiRetries';
import { groupStepRuns } from './groupStepRuns';
import { StepGroup } from './StepGroup';
import { ledgerRecord } from './ledgerRecord';
import { useLedgerView } from '@/hooks/useLedgerView';
import { ProjectSelectorPage } from '@/pages/ProjectSelectorPage';
import { useSessionContext } from '../../contexts/SessionContext';
import { useSessionParentState } from '@/hooks/useSessionParent';
import { useChatStreamContext } from '../../contexts/ChatStreamContext';
import { StreamErrorBanner } from './StreamErrorBanner';
import './streaming.css';
import { ApiRetryIndicator } from "./StreamingIndicator/ApiRetryIndicator.tsx";
import { useWorkingLabel } from './StreamingIndicator/useWorkingLabel';
import { RecoveryIndicator } from "./StreamingIndicator/RecoveryIndicator.tsx";
import { EmptyState } from './EmptyState';
import { TranscriptPending } from './TranscriptPending';
import { LoadedMessageDto, getTextContent } from '../../types';
import { LoadedMessageType } from '../../dto/common';
import { parseUserContent } from './message-renderers/utils/parseUserContent';
import { provideMessageText } from '@/components/ContextMenu/messageTextSource';
import { SectionFoldContext } from './SectionFoldContext';
import { SendActionsContext } from './SendActionsContext';
import { useSendActions } from './useSendActions';
import { useCliConfigOrNull } from '@/contexts/CliConfigContext';
import { engineCapabilitiesFor } from '@/shared';
import { NativeCheckpointsDialog } from '@/components/ConversationTools/NativeCheckpointsDialog';
import { useSectionFold } from './useSectionFold';
import { CollapsedReplyNotice } from './CollapsedReplyNotice';
import { LastReplyActions } from './LastReplyActions';
import { useTranslation } from '@/i18n';
import { useDeferredPageActivity } from './performance/usePageActivity';
import { useLowResourceMode } from './performance/useLowResourceMode';
import { useRetainedSnapshot } from './performance/useRetainedSnapshot';
import { useMessageNavigation } from './performance/useMessageNavigation';
import { CHAT_FIND_REVEAL_EVENT } from './find/findInTranscript';
import { OpenStateChatContext } from './rememberedOpen';
import { citationsToMarkdown } from './citations/citations';
import { findSource, useWebSearchSources, WebSearchSourcesContext } from './citations/WebSearchSourcesContext';
import './performance/performance.css';

/** Below this a chat has too little off screen for skipping to pay for its observers. */
const LONG_CHAT_MESSAGES = 50;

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
  const { workingDirectory, currentSessionId, currentSessionHarness, inputMode } = useSessionContext();
  const lowResource = useLowResourceMode();
  // The Ledger view draws every step as its own line of the record, with its own coordinates.
  const ledger = useLedgerView();
  const pageActive = useDeferredPageActivity();
  const admittedMessages = useMemo(() => incomingMessages.filter(message => message.deliveryState !== 'queued'), [incomingMessages]);
  const retainedMessages = useRetainedSnapshot(admittedMessages, lowResource && !pageActive, currentSessionId);
  // A network outage adds one error and one resume notice per attempt; show the run as one line.
  const mergedMessages = useMemo(() => foldApiRetries(retainedMessages), [retainedMessages]);
  const longChat = mergedMessages.length >= LONG_CHAT_MESSAGES;
  // Low resource mode also stops updating distant rows; any long chat skips their layout and paint.
  const suspendDistantMessages = lowResource && longChat;
  const { retry: onRetry, apiRecoveryStatus, apiRetry, oldestLoadedUuid, sendMessage, historyPending } = useChatStreamContext();
  // A pending automatic retry has ended its turn but not the user's task.
  const recovery = apiRecoveryStatus && apiRecoveryStatus.phase !== 'failed' ? apiRecoveryStatus : null;
  const containerRef = useRef<HTMLDivElement>(null);
  const debugMessages = useRef(mergedMessages);
  useLayoutEffect(() => { debugMessages.current = mergedMessages; }, [mergedMessages]);
  // One stable handler lets historical rows bail out without retaining the
  // history/index from their last render. This is the production JSONL logger
  // for both section heads and reply entries, read at the moment of the click.
  const onDebugMessage = useCallback((message: LoadedMessageDto) => {
    const mergedMessages = debugMessages.current;
    console.log(message, mergedMessages.indexOf(message), mergedMessages); // NEVER REMOVE THIS LINE
  }, []);

  // Auto-scroll is driven by ChatPage's scroll/layout observer, which scrolls
  // the container directly — this component only renders the messages.

  // Above the early returns below: hooks cannot run conditionally.
  const sections = useMemo(() => groupIntoSendSections(mergedMessages), [mergedMessages]);
  // Runs of consecutive tool-only replies are drawn as one card of steps.
  const bodies = useMemo(() => sections.map(section => groupStepRuns(section.body)), [sections]);
  const workingLabel = useWorkingLabel(mergedMessages, isStreaming);
  const fold = useSectionFold();
  // Rewind and fork are answered from the whole transcript, so they are worked
  // out here and handed down rather than recomputed inside each send's menu.
  const [checkpointTarget, setCheckpointTarget] = useState<{ messageId: string; onUndone?: (restored?: boolean) => void; mode?: 'undo' | 'regenerate' } | null>(null);
  const catalog = useCliConfigOrNull();
  const canNativeRewind = currentSessionHarness === 'native' && catalog?.controlResponse?.response.response.capabilities?.rewind === true;
  const openNativeCheckpoint = useCallback((messageId: string, onUndone?: (restored?: boolean) => void, mode?: 'undo' | 'regenerate') => setCheckpointTarget({ messageId, onUndone, mode }), []);
  // A delegated child is read-only: the core refuses to take its turns back, so none is offered (nor
  // until it is known whether this chat is one).
  const owner = useSessionParentState(currentSessionId, workingDirectory);
  const isDelegatedChild = !owner.settled || owner.parent !== null;
  // An OpenCode, DeepSeek or Codex chat can neither be rewound nor branched: the menu offers neither.
  const runtimeCapabilities = engineCapabilitiesFor(currentSessionHarness ?? 'claude', catalog?.controlResponse?.response.response.capabilities);
  const sendActions = useSendActions(mergedMessages, canNativeRewind ? openNativeCheckpoint : undefined, { isStreaming, inputMode, sendMessage, isDelegatedChild }, { fork: runtimeCapabilities.fork, rewind: runtimeCapabilities.rewind });
  useEffect(() => setCheckpointTarget(null), [currentSessionId, workingDirectory]);
  useMessageNavigation({
    sessionId: currentSessionId, messages: mergedMessages, hasMore, oldestLoadedUuid, isLoadingMore, onLoadMore,
    expandForMessage: uuid => {
      const section = sections.find(item => item.head?.uuid === uuid || item.body.some(message => message.uuid === uuid));
      if (section && fold.isCollapsed(section.key)) fold.toggle(section.key);
    },
  });

  // Find in chat reached a match in a folded section.
  useEffect(() => {
    const onReveal = (event: Event) => {
      const key = (event.target as Element).closest?.('[data-send-section]')?.getAttribute('data-send-section');
      if (key && fold.isCollapsed(key)) fold.toggle(key);
    };
    window.addEventListener(CHAT_FIND_REVEAL_EVENT, onReveal);
    return () => window.removeEventListener(CHAT_FIND_REVEAL_EVENT, onReveal);
  }, [fold]);

  // The chat's web searches, for the citation chips in its replies.
  const webSearchSources = useWebSearchSources(mergedMessages);
  // "Copy message" in the context menu copies what was written, not what the page drew; a cited
  // source becomes a Markdown link to it, since its anchor means nothing outside this chat.
  useEffect(() => provideMessageText(uuid => {
    const message = mergedMessages.find(item => item.uuid === uuid);
    if (!message) return null;
    const raw = getTextContent(message);
    const text = message.type === LoadedMessageType.User
      ? parseUserContent(raw).text
      : citationsToMarkdown(raw, citation => findSource(webSearchSources, citation));
    return text.trim() ? text.trim() : null;
  }), [mergedMessages, webSearchSources]);
  // The answer of the last turn for its Copy button: the last text the agent wrote in it, as the
  // context menu would copy it.
  const lastReply = useMemo(() => {
    const body = sections[sections.length - 1]?.body ?? [];
    for (let index = body.length - 1; index >= 0; index--) {
      if (body[index].type !== LoadedMessageType.Assistant) continue;
      const raw = getTextContent(body[index]).trim();
      if (raw) return citationsToMarkdown(raw, citation => findSource(webSearchSources, citation)).trim();
    }
    return undefined;
  }, [sections, webSearchSources]);

  const isEmpty = mergedMessages.length === 0;

  // No working directory: show ProjectSelector or loading
  if (!workingDirectory) {
    return <ProjectSelectorPage />;
  }

  // Empty state: no messages yet, or none read yet
  if (isEmpty) {
    return historyPending ? <TranscriptPending /> : <EmptyState />;
  }

  // Render messages with widgets
  return (
    // `mt-auto`, not `flex-1`: a short conversation sits at the bottom of the
    // column, directly above the composer, as on board 2A. (`justify-end` on the
    // scroll container would make the top of a long one unreachable.)
    <div ref={containerRef} className="mt-auto text-xs">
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
      <OpenStateChatContext.Provider value={currentSessionId}>
      <WebSearchSourcesContext.Provider value={webSearchSources}>
      <SectionFoldContext.Provider value={fold}>
      <SendActionsContext.Provider value={sendActions}>
      {sections.map((section, sectionIndex) => (
        /*
          `data-send-section` is how the fold measures this section's reply
          before dropping it — see `useSectionFold`. It has to be an attribute
          rather than a ref because the two controls that collapse a section
          (the fold arrow and the ⋮ menu) sit several memoised layers below
          this list and reach the fold only through context.
        */
        <div key={section.key} data-send-section={section.key}>
          {/* User prompts stay in the transcript and scroll away with their replies. */}
          {section.head && (
            <ChatMessageRow message={section.head} sessionId={currentSessionId} onRetry={onRetry}
              sectionKey={section.key} enabled={false} onDebugMessage={onDebugMessage} />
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
            {bodies[sectionIndex].map(item => item.kind === 'message' ? (
              <ChatMessageRow key={item.message.uuid} message={item.message} sessionId={currentSessionId} onRetry={onRetry}
                enabled={suspendDistantMessages && !fold.isCollapsed(section.key)} skipDistant={longChat && !fold.isCollapsed(section.key)} onDebugMessage={onDebugMessage} />
            ) : ledger ? item.messages.map(message => (
              <ChatMessageRow key={message.uuid} message={message} sessionId={currentSessionId} onRetry={onRetry}
                enabled={suspendDistantMessages && !fold.isCollapsed(section.key)} skipDistant={longChat && !fold.isCollapsed(section.key)} onDebugMessage={onDebugMessage} />
            )) : (
              <StepGroup key={`steps-${item.messages[0].uuid}`} entryId={item.messages[0].uuid} summary={item.summary}
                record={ledgerRecord(item.messages[0])}>
                {item.messages.map(message => (
                  <ChatMessageRow key={message.uuid} message={message} sessionId={currentSessionId} onRetry={onRetry} plain
                    enabled={suspendDistantMessages && !fold.isCollapsed(section.key)} skipDistant={longChat && !fold.isCollapsed(section.key)} onDebugMessage={onDebugMessage} />
                ))}
              </StepGroup>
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
      </WebSearchSourcesContext.Provider>
      </OpenStateChatContext.Provider>
      {!isStreaming && !sendActions?.editing && sections.length > 0 && (
        <LastReplyActions
          text={lastReply}
          onRegenerate={sendActions?.canRegenerate?.(sections[sections.length - 1].key)
            ? () => sendActions?.regenerate?.(sections[sections.length - 1].key)
            : undefined} />
      )}
      {isStreaming
        ? <ApiRetryIndicator retry={apiRetry} lowResource={lowResource}
            label={recovery?.phase === 'compacting' ? t('apiRecovery.compacting') : workingLabel} />
        : recovery && <RecoveryIndicator status={recovery} lowResource={lowResource} />}
      <StreamErrorBanner />
      {checkpointTarget && <NativeCheckpointsDialog
        messageId={checkpointTarget.messageId}
        mode={checkpointTarget.mode}
        onClose={() => setCheckpointTarget(null)}
        onUndone={checkpointTarget.onUndone && ((restored?: boolean) => {
          setCheckpointTarget(null);
          checkpointTarget.onUndone?.(restored);
        })}
      />}
    </div>
  );
}
