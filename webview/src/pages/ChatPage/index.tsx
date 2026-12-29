import { useChatHeaderHeight } from './layout';
import React, { useCallback, useEffect, useLayoutEffect, useRef, useState, useMemo } from 'react';
import { ChevronDownIcon } from '@heroicons/react/20/solid';
import { ChatInput } from './ChatInput';
import { SessionHeader } from './SessionHeader';
import { ChatMessageArea } from './ChatMessageArea';
import { PromptOwnedToolContext } from './message-renderers/ToolRenderers/common/promptOwned';
import { AwaitingApprovalToolContext } from './message-renderers/ToolRenderers/common/awaitingApproval';
import { PromptDock } from './PromptDock';
import { ChangesBar } from './changes/ChangesBar';
import { useExportChat } from './exportChat';
import { useLoadEverything } from './loadEverything';
import { useNativeChatTransfer } from './SessionHeader/nativeChatTransfer';
import { useSessionChanges } from './changes/useSessionChanges';
import { hasCommandCalls } from './changes/sessionChanges';
import { PermissionBanner } from './PermissionBanner';
import { SecretRequestCard } from './PermissionBanner/SecretRequestCard';
import { NewChatOfferCard } from './PermissionBanner/NewChatOfferCard';
import { TaskPlanCard } from './PermissionBanner/TaskPlanCard';
import { AskUserQuestionInputPanel } from './AskUserQuestionInputPanel';
import { AcceptPlanPanel } from './AcceptPlanPanel';
import { BannerArea } from './BannerArea';
import { SettingsFileWarningBanner } from './SettingsFileWarningBanner';
import { UpdateBanner } from '@/components/AppUpdate/UpdateBanner';
import { ChatActivityStatus } from './ChatActivityStatus';
import { BackgroundTasksPanel } from './BackgroundTasksPanel';
import { NativeChildRequests, NativeDelegationCard } from './BackgroundTasksPanel/NativeTasks';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { ScheduledMessagesPanel, ScheduledMessageEditOverlay } from './ScheduledMessagesPanel';
import { RuntimeMcpModal } from '@/components/McpModal/RuntimeMcpModal';
import { CHAT_FOOTER_ID } from './chatFooter';
import { LEDGER_WELCOME_SLOT_ID } from './LedgerWelcome';
import { OPEN_MCP_MODAL_EVENT } from '@/commandPalette/sections/customize/items';
import { MCP_SERVERS_QUERY_KEY } from '@/hooks/useMcpServers';
import { useQueryClient } from '@tanstack/react-query';
import { useChatInputFocus } from '../../contexts/ChatInputFocusContext';
import { useChatStreamContext, useChatStreamMessages, type MovedMessage } from '../../contexts/ChatStreamContext';
import { useSessionContext } from '../../contexts/SessionContext';
import { useSessionParent } from '@/hooks/useSessionParent';
import { ChildChatBar } from './ChildChatBar';
import { GoalStatusLine, latestGoalOf } from './GoalStatusLine';
import { UnattendedDeclines } from './UnattendedDeclines';
import { useAwaitingNotifications } from '../../hooks';
import { usePendingAskUserQuestion } from '../../hooks/usePendingAskUserQuestion';
import { usePendingNativeQuestion } from '../../hooks/usePendingNativeQuestion';
import { usePendingPermissions } from '../../hooks/usePendingPermissions';
import { usePendingPlanApproval } from '../../hooks/usePendingPlanApproval';
import { useNotificationSound } from '@/notifications';
import { ProjectUnavailable } from './ProjectUnavailable';
import { useSettings } from '@/contexts/SettingsContext';
import { ChatHarnessContext, resolveChatHarness } from '@/hooks/useChatHarness';
import { SettingKey } from '@/types/settings';
import { clampAutoScrollThreshold, nextAutoFollow, shouldShowScrollToBottom, AUTO_SCROLL_THRESHOLD_DEFAULT, AUTO_SCROLL_BOTTOM_EPS } from '@/utils/autoScroll';
import { useApi } from '../../contexts/ApiContext';
import { createToolResultMerger } from './mergeToolResults';
import { observeChatScroll } from './observeChatScroll';
import { restoreQueuedMessages } from './restoreQueuedMessages';
import { useRetainedSnapshot } from './performance/useRetainedSnapshot';
import { useDeferredPageActivity } from './performance/usePageActivity';
import { useLowResourceMode } from './performance/useLowResourceMode';
import { QueueStatusBanner } from '@/components/RuntimeResources/QueueStatusBanner';
import { isOlderPagePrepend, findNewestUserUuid } from './paging';
import { useTranslation } from '@/i18n';
import { AutoResumeProvider } from '@/contexts/AutoResumeContext';
import { MessageNavigator } from './messageNavigator/MessageNavigator';
import { PlanStatusLine, latestPlanOf } from './PlanStatusLine';
import { isPlainTranscriptClick, pressedBottomPanel, pressedControl, pressedTranscript } from './composerFocusOnPress';
import { markHistoryCommitted } from '@/performance/startupDiagnostics';
import { usePublishSessionWaiting } from '@/components/AppShell/AppShellContext';
import { useTaskbarState } from '@/hooks/useTaskbarState';
import { BottomPanelHost, CHAT_MIN_PX } from './panels/BottomPanelHost';
import { CanvasWatcher } from './panels/CanvasPanel';
import { NotesKeeper } from './panels/NotesKeeper';
import { toggleLastPanel, togglePanel, useSideDockWidth } from './panels/panelState';
import { isTerminalTarget } from '@/utils/browserGuard';
import { shortcutMatches } from '@/shortcuts/registry';
import { JournalStatusLine } from './JournalStatusLine';
import { IdleCompactionNotice } from './IdleCompactionNotice';
import { WhereWeLeftOff } from './assist/WhereWeLeftOff';
import { NativeProcessesBar } from './NativeProcessesBar';
import { ChangeExplanationHost } from './summary/ChangeExplanationHost';
import { ChatPlaceLine } from './summary/ChatPlaceLine';
import { SummaryColumn } from './summary/SummaryColumn';
import { SUMMARY_WIDTH_PX } from './summary/summaryState';
import { useChatSummary } from './summary/useChatSummary';
import { ChatFindBar } from './find/ChatFindBar';
import { QuoteSelectionButton } from './QuoteSelectionButton';
import { TaskBoard } from './taskBoard/TaskBoard';
import { setBoardOpen, toggleBoard, useBoardOpen } from './taskBoard/boardState';
import { useTaskBoardLayout } from './taskBoard/useTaskBoardLayout';
import { useAutoOpenBoard } from './taskBoard/useAutoOpenBoard';
import { useLedgerView } from '@/hooks/useLedgerView';

export function ChatPage() {
  return (
    <AutoResumeProvider>
      <ChatPageContent />
    </AutoResumeProvider>
  );
}

function ChatPageContent() {
  const { t } = useTranslation('chat');
  const ledger = useLedgerView();
  const nativeTasks = useNativeTasks();
  const headerHeight = useChatHeaderHeight();
  // ENV-based API access does not require a Claude account login.

  // McpModal loads its servers on demand. Eager discovery boots extra CLI
  // processes (and configured servers) while the user is sending a first chat.
  const queryClient = useQueryClient();
  const [mcpModalOpen, setMcpModalOpen] = useState(false);

  const api = useApi();
  const { textareaRef, focus: focusInput, toWaitingCard } = useChatInputFocus();
  const handleFindClosed = useCallback(() => {
    if (!toWaitingCard()) focusInput();
  }, [toWaitingCard, focusInput]);
  const { currentSessionId, currentSession, currentSessionHarness, workingDirectory } = useSessionContext();
  // A child chat is the parent's work: it shows what the child does and takes no message.
  const childChat = useSessionParent(currentSessionId, workingDirectory);
  const { isStreaming, hasMoreOlder, oldestLoadedUuid, moveToNewChat, historyPending } = useChatStreamContext();
  const messages = useChatStreamMessages();
  const { pending: pendingCliAnswer, dismiss, restore } = usePendingAskUserQuestion(messages, isStreaming);
  const { pending: pendingNativeQuestion, answer: answerNativeQuestion, decline: declineNativeQuestion } = usePendingNativeQuestion();
  const pendingUserAnswer = pendingCliAnswer ?? pendingNativeQuestion;
  const { pending: pendingPermission, approve: approvePermission, approveForSession, approveForEveryChat, approveWithRule, deny: denyPermission } = usePendingPermissions();
  const { pending: pendingPlan, approve: approvePlan, deny: denyPlan } = usePendingPlanApproval();
  const { selection: soundSelection } = useNotificationSound();
  const { settings, projectError } = useSettings();
  const projectUnavailable = !!projectError;
  // A turn in this window shows in the taskbar; one that is not in front calls
  // for the user when it starts waiting or when it finishes.
  const waitingForUser = !!(pendingUserAnswer || pendingPlan || pendingPermission || nativeTasks?.pending.length);
  useTaskbarState(isStreaming || waitingForUser, waitingForUser);
  const harness = resolveChatHarness(currentSession, settings[SettingKey.HARNESS], currentSessionHarness);
  // The task board: on the inline end of a built-in chat, beside it or, in a narrow window, over it.
  const pageRef = useRef<HTMLDivElement>(null);
  const boardShown = useBoardOpen() && harness === 'native';
  const board = useTaskBoardLayout(pageRef, boardShown);
  // Work starting opens it by itself, once a run, unless the user closed it in this chat.
  useAutoOpenBoard(currentSessionId, harness === 'native' ? nativeTasks?.group : null);
  useEffect(() => {
    const handler = () => {
      if (harness !== 'native') void queryClient.invalidateQueries({ queryKey: MCP_SERVERS_QUERY_KEY });
      setMcpModalOpen(true);
    };
    window.addEventListener(OPEN_MCP_MODAL_EVENT, handler);
    return () => window.removeEventListener(OPEN_MCP_MODAL_EVENT, handler);
  }, [queryClient, harness]);
  const autoScrollThreshold = clampAutoScrollThreshold(
    settings[SettingKey.AUTO_SCROLL_THRESHOLD] ?? AUTO_SCROLL_THRESHOLD_DEFAULT,
  );
  const scrollContainerRef = useRef<HTMLDivElement>(null);

  // Scroll position & page tracking refs
  const isInitialScrollDoneRef = useRef(false);
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const isLoadingMoreRef = useRef(false);
  const hasMoreOlderRef = useRef(false);
  // Reactive mirror of isLoadingMoreRef so the "loading earlier" indicator updates
  // immediately (the ref alone can't drive a re-render → the indicator lagged).
  const [isLoadingMore, setIsLoadingMore] = useState(false);

  // Refs for scroll anchoring during prepend paging
  const prevScrollHeightRef = useRef(0);
  const prevOldestUuidRef = useRef<string | null>(null);
  const prevCountRef = useRef(0);

  // Read current state from coalesced scroll/layout measurements.
  const messagesRef = useRef(messages);
  const currentSessionIdRef = useRef(currentSessionId);
  const hasMessagesRef = useRef(false);

  useEffect(() => {
    messagesRef.current = messages;
    currentSessionIdRef.current = currentSessionId;
    hasMessagesRef.current = messages.length > 0;
  }, [messages, currentSessionId]);

  // Auto-follow tracks user *intent*, not viewport position.
  const autoFollowRef = useRef(true);
  const prevScrollTopRef = useRef(0);
  const lastScrollHeightRef = useRef(0);
  const [showScrollButton, setShowScrollButton] = useState(false);
  const scheduleScrollRef = useRef<(() => void) | null>(null);

  // uuid of the newest user message we last re-armed auto-follow for, so a
  // fresh send is detected even after the user scrolled auto-follow off.
  const lastFollowedUserUuidRef = useRef<string | null>(null);

  useEffect(() => {
    hasMoreOlderRef.current = hasMoreOlder;
  }, [hasMoreOlder]);

  // Clean up timers on unmount
  useEffect(() => {
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    };
  }, []);

  // Track session change. Before the paint, and before the layout effects below measure the new chat.
  useLayoutEffect(() => {
    isInitialScrollDoneRef.current = false;
    autoFollowRef.current = true;
    prevOldestUuidRef.current = null;
    isLoadingMoreRef.current = false;
    setIsLoadingMore(false);
  }, [currentSessionId]);

  // Re-arm auto-follow whenever a new user message is sent, even if the user had
  // scrolled up and turned auto-follow off. Detected via the newest User-typed
  // message's uuid changing (not "last array element is user" — a non-streaming
  // send also appends an assistant placeholder after it). This effect only
  // writes refs, so it never triggers an extra render.
  useEffect(() => {
    const uuid = findNewestUserUuid(messages);
    if (uuid && uuid !== lastFollowedUserUuidRef.current) {
      lastFollowedUserUuidRef.current = uuid;
      autoFollowRef.current = true;
    }
  }, [messages]);

  // restoreQueuedMessages runs first: it turns the CLI's queue bookkeeping back
  // into the user messages it never wrote to the session file, so mergeToolResults
  // sees the same shape it would for any other conversation.
  // currentSessionId is a reset key: each chat gets a fresh merger and its cache.
  // eslint-disable-next-line react-hooks/exhaustive-deps -- see above
  const mergeToolResults = useMemo(() => createToolResultMerger(), [currentSessionId]);
  const lowResource = useLowResourceMode();
  const pageActive = useDeferredPageActivity();
  const visibleMessages = useRetainedSnapshot(messages, lowResource && !pageActive, currentSessionId);
  const mergedMessages = useMemo(
    () => mergeToolResults(restoreQueuedMessages(visibleMessages)),
    [visibleMessages, mergeToolResults],
  );
  useEffect(() => { markHistoryCommitted(); }, [mergedMessages]);
  const loadOlderForExport = useCallback(
    (sessionId: string, beforeUuid: string) => api.sessions.loadOlder(sessionId, beforeUuid),
    [api.sessions],
  );
  // Every entry as it came, not `mergedMessages`: that folds a tool's result into its call.
  useNativeChatTransfer();
  useExportChat({
    sessionId: currentSessionId,
    title: currentSession?.title ?? '',
    messages,
    hasMoreOlder,
    oldestLoadedUuid,
    loadOlder: loadOlderForExport,
  });
  // The files changed so far, for the bar above the composer. Nothing is running
  // or waiting once the stream has stopped, so an unanswered call is then a dead one.
  const sessionChanges = useSessionChanges(mergedMessages, !isStreaming);
  // Older pages that are not loaded hold edits the bar cannot count; it says so and loads them.
  const loadOlderPages = useLoadEverything({
    sessionId: currentSessionId,
    hasMoreOlder,
    oldestLoadedUuid,
    loadOlder: loadOlderForExport,
  });
  // A command's effects are in no tool call, so once such a turn is over the bar asks git.
  const askGitForChanges = useMemo(() => !isStreaming && hasCommandCalls(mergedMessages), [isStreaming, mergedMessages]);
  // While a native run is going or waiting and its plan has unfinished steps, a
  // compact line above the composer says where the work stands (readability
  // brief, "Plan"). A plan left unfinished by an ended run keeps only its entry
  // in the transcript.
  const plan = harness === 'native' ? latestPlanOf(mergedMessages) : undefined;
  const goal = harness === 'native' ? latestGoalOf(mergedMessages) : undefined;

  // Scroll preservation on older-page prepend.
  //
  // Anchoring is keyed purely on oldestLoadedUuid changing to a different non-null
  // value — i.e. an actual older-page prepend. Streaming deltas grow the newest
  // messages and leave oldestLoadedUuid untouched, so they never enter the
  // anchoring branch (a streaming delta doing so is what made the viewport jump).
  // The loading guard is intentionally neither read nor cleared here; its lifecycle
  // is owned by the loadOlder promise (see loadMore), so a mid-request streaming
  // delta can no longer release it early.
  useLayoutEffect(() => {
    const el = scrollContainerRef.current;
    if (!el || !currentSessionId) return;

    // A shorter list is no older page: the chat was read again and its older pages are gone.
    const prepended = messages.length > prevCountRef.current && isOlderPagePrepend(prevOldestUuidRef.current, oldestLoadedUuid);
    if (prepended) {
      // Older messages were prepended, adjust scroll position to prevent jumping
      const newScrollHeight = el.scrollHeight;
      const heightDiff = newScrollHeight - prevScrollHeightRef.current;
      el.scrollTop = prevScrollTopRef.current + heightDiff;

      // Sync scroll baselines
      prevScrollTopRef.current = el.scrollTop;
      lastScrollHeightRef.current = el.scrollHeight;
    }

    prevScrollHeightRef.current = el.scrollHeight;
    prevOldestUuidRef.current = oldestLoadedUuid;
    prevCountRef.current = messages.length;
  }, [messages, oldestLoadedUuid, currentSessionId]);

  // Where a chat opens: where the user left it, else at its newest message.
  const positionOnOpen = useCallback((el: HTMLElement, sessionId: string | null) => {
    const key = `aibridge:scroll:${sessionId}`;
    const cached = localStorage.getItem(key);
    if (cached) {
      const top = Number(cached);
      el.scrollTop = top;
      localStorage.removeItem(key);
      const cachedDist = el.scrollHeight - top - el.clientHeight;
      autoFollowRef.current = cachedDist <= autoScrollThreshold;
    } else {
      // Default: instant scroll to bottom
      el.scrollTop = el.scrollHeight;
      autoFollowRef.current = true;
    }
    isInitialScrollDoneRef.current = true;
    setShowScrollButton(false);
    prevScrollTopRef.current = el.scrollTop;
    lastScrollHeightRef.current = el.scrollHeight;
  }, [autoScrollThreshold]);

  // In the same paint as its messages, so an opened chat does not first show its top.
  useLayoutEffect(() => {
    const el = scrollContainerRef.current;
    if (el && !isInitialScrollDoneRef.current && messages.length > 0 && el.scrollHeight > 0) positionOnOpen(el, currentSessionId);
  }, [messages, currentSessionId, positionOnOpen]);

  // Scroll/layout events schedule at most one measurement per frame. An idle
  // transcript needs no animation loop or repeated geometry/state reads.
  useEffect(() => {
    const element = scrollContainerRef.current;
    if (!element) return;
    const tick = () => {
      const el = scrollContainerRef.current;
      if (el) {
        const msgs = messagesRef.current;
        const sid = currentSessionIdRef.current;

        // 1. Initial scroll positioning (instant)
        if (!isInitialScrollDoneRef.current && msgs.length > 0 && el.scrollHeight > 0) {
          positionOnOpen(el, sid);
        } else {
          // 2. Normal auto-scroll follow
          const dist = el.scrollHeight - el.scrollTop - el.clientHeight;
          const delta = el.scrollTop - prevScrollTopRef.current;
          const next = nextAutoFollow(autoFollowRef.current, delta, dist, autoScrollThreshold);
          autoFollowRef.current = next;

          const show = shouldShowScrollToBottom(next, hasMessagesRef.current, dist, autoScrollThreshold);
          setShowScrollButton(prev => (prev === show ? prev : show));

          const grew = el.scrollHeight !== lastScrollHeightRef.current;
          if (next && grew && dist > AUTO_SCROLL_BOTTOM_EPS) {
            // Instant, streaming included. A smooth scroll restarts its animation on
            // every growth, so the viewport never stops moving and every frame is a
            // full repaint — in the IDE's off-screen browser, a full copy into Swing.
            el.scrollTo({ top: el.scrollHeight, behavior: 'auto' });
          }
          lastScrollHeightRef.current = el.scrollHeight;
          prevScrollTopRef.current = el.scrollTop;
        }
      }
    };
    const observer = observeChatScroll(element, tick);
    scheduleScrollRef.current = observer.schedule;
    return () => {
      scheduleScrollRef.current = null;
      observer.dispose();
    };
  }, [autoScrollThreshold, positionOnOpen]);

  // Content can change without resizing (for example a fresh send re-arms
  // auto-follow). Run after the state/ref effects above have committed.
  useEffect(() => {
    scheduleScrollRef.current?.();
  }, [messages, isStreaming, currentSessionId]);

  const scrollToBottom = useCallback(() => {
    const el = scrollContainerRef.current;
    if (!el) return;
    // The rows on the way down wake and take their real height, and the reply may
    // still grow. Following again is what lands on the bottom they end up with.
    autoFollowRef.current = true;
    // Only the transcript moves. scrollIntoView on a marker at its end also scrolled
    // every ancestor that could scroll, and once one of them had overflow it lifted
    // the whole shell: the composer at the top of the window, the rail cut off.
    el.scrollTo({ top: el.scrollHeight, behavior: 'smooth' });
  }, []);

  useAwaitingNotifications(currentSession?.title ?? null, soundSelection, {
    pendingPermission: pendingPermission !== null || !!nativeTasks?.pending.length,
    pendingPlanApproval: pendingPlan !== null,
    pendingUserAnswer: pendingUserAnswer !== null,
  });
  // The session rail marks this conversation as waiting on the user with the
  // same answer the activity line below passes to ChatActivityStatus.
  usePublishSessionWaiting(!!(pendingUserAnswer || pendingPlan || pendingPermission || nativeTasks?.pending.length));

  const loadMore = useCallback(() => {
    const el = scrollContainerRef.current;
    if (!el || !hasMoreOlderRef.current || !oldestLoadedUuid || isLoadingMoreRef.current || !currentSessionId) return;

    isLoadingMoreRef.current = true;
    setIsLoadingMore(true);
    prevScrollHeightRef.current = el.scrollHeight;
    prevScrollTopRef.current = el.scrollTop;

    // The loading guard is closed by the request's own lifecycle, not a wall-clock
    // guess: loadOlder resolves on the backend ACK (the handler sends SESSION_LOADED
    // then ACK). The .finally() clears the guard for every outcome — a normal page,
    // an empty page, an all-duplicate page, or an error — so paging can neither get
    // permanently stuck nor fire a duplicate request with the same cursor while one
    // is still in flight.
    api.sessions.loadOlder(currentSessionId, oldestLoadedUuid)
      .catch(err => {
        console.error('[ChatPage] Failed to load older messages:', err);
      })
      .finally(() => {
        isLoadingMoreRef.current = false;
        setIsLoadingMore(false);
      });
  }, [currentSessionId, oldestLoadedUuid, api.sessions]);

  const handleScroll = useCallback(() => {
    const el = scrollContainerRef.current;
    if (!el) return;

    // 1. Debounced save scroll position to localStorage
    if (currentSessionId) {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      // Where this chat stands now: by the time it is written another chat may be on the page.
      const top = el.scrollTop;
      saveTimerRef.current = setTimeout(() => {
        localStorage.setItem(`aibridge:scroll:${currentSessionId}`, String(top));
      }, 300);
    }

    // 2. Prefetch the next page ~one viewport BEFORE the top, so older messages
    //    are already in place by the time the user scrolls up — smooth, no wall.
    const prefetchMargin = Math.max(400, el.clientHeight);
    if (el.scrollTop < prefetchMargin && hasMoreOlderRef.current && oldestLoadedUuid && !isLoadingMoreRef.current) {
      loadMore();
    }
  }, [currentSessionId, oldestLoadedUuid, loadMore]);

  // A click on an empty area moves focus to the textarea
  // Checked on mousedown, so activeElement can be compared before focus moves
  const handleContainerMouseDown = useCallback((e: React.MouseEvent) => {
    // Only the primary button asks for the composer: a right-click opens the
    // context menu for whatever is under it.
    if (e.button !== 0) return;
    if (pressedControl(e.nativeEvent)) return;
    // The bottom panels keep their own focus (typing in a terminal, walking the tree).
    if (pressedBottomPanel(e.nativeEvent)) return;
    // The transcript answers on click instead — see handleTranscriptClick.
    if (pressedTranscript(e.nativeEvent)) return;
    // Reading the transcript must not reopen a deliberately collapsed composer.
    if (textareaRef.current?.closest('[hidden]')) return;
    if (document.activeElement === textareaRef.current) {
      // Already focused: keep the browser from taking focus away
      // e.preventDefault();
      return;
    }
    e.preventDefault();
    focusInput();
  }, [textareaRef, focusInput]);

  // A plain click in the transcript still lands the caret in the composer, but
  // only once it is clear the press did not select anything.
  const handleTranscriptClick = useCallback((e: React.MouseEvent) => {
    if (!isPlainTranscriptClick(e.nativeEvent, document.getSelection())) return;
    if (textareaRef.current?.closest('[hidden]')) return;
    if (document.activeElement === textareaRef.current) return;
    // A quick second press (a double-click) may follow and select a word;
    // taking focus after it would drop that selection again.
    requestAnimationFrame(() => {
      if (document.getSelection()?.isCollapsed === false) return;
      focusInput();
    });
  }, [textareaRef, focusInput]);

  // Ctrl+` opens the user's terminal panel and closes it again. Capture phase and
  // stopPropagation, so the key never reaches the shell once the panel is open.
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (!shortcutMatches('toggle-terminal', event)) return;
      event.preventDefault();
      event.stopPropagation();
      togglePanel('terminal');
    };
    window.addEventListener('keydown', handler, true);
    return () => window.removeEventListener('keydown', handler, true);
  }, []);

  // The message box, the Changes tab and the panels, from anywhere but the terminal panel, whose
  // shell owns Ctrl+L (clear) and Ctrl+J (a new line).
  useEffect(() => {
    const handler = (event: KeyboardEvent) => {
      if (isTerminalTarget(event.target)) return;
      if (shortcutMatches('focus-composer', event)) focusInput();
      else if (shortcutMatches('toggle-changes', event)) togglePanel('changes');
      else if (shortcutMatches('toggle-panels', event)) toggleLastPanel();
      else return;
      event.preventDefault();
      event.stopPropagation();
    };
    window.addEventListener('keydown', handler, true);
    return () => window.removeEventListener('keydown', handler, true);
  }, [focusInput]);

  // The task board's key, wherever focus is. A chat on another agent has no board to show.
  useEffect(() => {
    if (harness !== 'native') return;
    const handler = (event: KeyboardEvent) => {
      if (!shortcutMatches('toggle-task-board', event)) return;
      event.preventDefault();
      event.stopPropagation();
      toggleBoard(currentSessionId);
    };
    window.addEventListener('keydown', handler, true);
    return () => window.removeEventListener('keydown', handler, true);
  }, [harness, currentSessionId]);

  // What stands at the chat's inline end: a docked task board, and beside it the side dock of the
  // panels. The chat column gives both their room.
  const boardEnd = boardShown && board.docked ? board.width : 0;
  const sideDockWidth = useSideDockWidth();
  // The summary stands where the side dock and the board do, while neither is open.
  const summary = useChatSummary({ page: pageRef, working: isStreaming, changes: sessionChanges, covered: boardShown });
  const summaryEnd = summary.place === 'beside' ? SUMMARY_WIDTH_PX : 0;
  // What the conversation changed stands at the side, in the summary or the side dock; the bar over
  // the composer is for a chat with neither.
  const changesBar = summaryEnd === 0 && sideDockWidth === 0
    && <ChangesBar changes={sessionChanges} askGit={askGitForChanges} partial={hasMoreOlder} loadOlder={loadOlderPages} />;

  return (
    <ChatHarnessContext.Provider value={harness}>
    <div ref={pageRef} className="scene-through flex flex-col absolute inset-0 bg-surface-base text-text-primary" onMouseDown={handleContainerMouseDown}
      data-ledger-welcome={ledger && mergedMessages.length === 0 && !historyPending && !childChat ? '' : undefined}
      style={boardEnd > 0 || sideDockWidth > 0 || summaryEnd > 0
        ? { paddingInlineEnd: sideDockWidth > 0 ? `calc(${boardEnd}px + min(${sideDockWidth}px, calc(100% - ${boardEnd + CHAT_MIN_PX}px)))` : boardEnd || summaryEnd }
        : undefined}>
      {/* This root fills the box it is given: the app shell's main area, or the window when there
          is no shell. (It used to be fixed to the viewport, which put it under the session rail.) */}
      {/* The transcript starts below the toolbar. */}
      <div className="scene-through absolute inset-x-0 top-0 bg-surface-base z-30" style={{ height: headerHeight }}>
        <SessionHeader />
      </div>

      <BannerArea>

        {projectUnavailable && <ProjectUnavailable />}
        <SettingsFileWarningBanner />
        <UpdateBanner />

      </BannerArea>

      {/* Messages Area. The wrapper gives the navigator a box that does not scroll. */}
      <div data-chat-messages className="relative flex flex-col flex-1 min-h-0 w-full">
      {/* Positioned, so an absolutely placed piece of an entry (the screen-reader label of
          EntryFrame) is clipped by the transcript and scrolls with it. Unpositioned, such a
          piece took the wrapper outside as its containing block, sat at its place far down the
          conversation and gave the shell an overflow that scrollIntoView then scrolled. */}
      <div ref={scrollContainerRef} data-chat-scroll onScroll={handleScroll} onClick={handleTranscriptClick} className="scene-through workbench-transcript relative flex flex-col flex-1 min-h-0 overflow-y-auto w-full pb-2 bg-surface-base" style={{ paddingTop: headerHeight }}>
        {/* The conversation column: centred, 880px at most with the gutters (848px of content). */}
        <div className="mx-auto flex w-full max-w-column flex-1 flex-col">
          {/* The open question is drawn as the card below, so its tool call is
              withheld from the stream (see PromptOwnedToolContext). */}
          <PromptOwnedToolContext.Provider value={pendingUserAnswer?.toolUse.id ?? null}>
            <AwaitingApprovalToolContext.Provider value={pendingPermission?.toolUseId ?? null}>
            <ChatMessageArea
              isStreaming={isStreaming && !pendingUserAnswer && !pendingPlan && !pendingPermission}
              mergedMessages={mergedMessages}
              hasMore={hasMoreOlder}
              isLoadingMore={isLoadingMore}
              onLoadMore={loadMore}
            />
            </AwaitingApprovalToolContext.Provider>
          </PromptOwnedToolContext.Provider>
          {harness === 'native' && <NativeDelegationCard />}

          {/* A question waiting on the user is the last entry of the stream, and
              stays pinned to the bottom of this area while it is open. The same
              panels as ever, in the same order of precedence; only where they sit
              changed (they used to replace the composer). */}
          {(pendingUserAnswer || pendingPlan || pendingPermission) && (
            <PromptDock>
              {pendingUserAnswer ? (
                <AskUserQuestionInputPanel
                    key={pendingNativeQuestion && !pendingCliAnswer ? pendingUserAnswer.controlRequestId : undefined}
                    toolUse={pendingUserAnswer.toolUse}
                    controlRequestId={pendingUserAnswer.controlRequestId}
                    onDismiss={() => dismiss(pendingUserAnswer.toolUse.id)}
                    onRestore={() => restore(pendingUserAnswer.toolUse.id, pendingUserAnswer.controlRequestId)}
                    native={pendingNativeQuestion && !pendingCliAnswer
                      ? { answer: answerNativeQuestion, decline: declineNativeQuestion, error: pendingNativeQuestion.error }
                      : undefined}
                />
              ) : pendingPlan ? (
                <AcceptPlanPanel
                    pending={pendingPlan}
                    onApprove={approvePlan}
                    onDeny={denyPlan}
                />
              ) : pendingPermission?.toolName === 'request_secret' && pendingPermission.runId ? (
                <SecretRequestCard
                    key={pendingPermission.controlRequestId}
                    permission={pendingPermission}
                    onSubmit={(secret) => approvePermission(pendingPermission.controlRequestId, { secret })}
                    onDeny={() => denyPermission(pendingPermission.controlRequestId)}
                />
              ) : pendingPermission?.toolName === 'propose_task_plan' && pendingPermission.runId ? (
                <TaskPlanCard
                    key={pendingPermission.controlRequestId}
                    permission={pendingPermission}
                    onApprove={(plan) => approvePermission(pendingPermission.controlRequestId, { plan })}
                    onReject={(reason) => denyPermission(pendingPermission.controlRequestId, reason)}
                />
              ) : pendingPermission?.toolName === 'offer_new_chat' && pendingPermission.runId ? (
                <NewChatOfferCard
                    key={pendingPermission.controlRequestId}
                    permission={pendingPermission}
                    onMove={() => approvePermission(pendingPermission.controlRequestId, {
                      onAccepted: (response) => {
                        const moved = response.newChat as MovedMessage | undefined;
                        if (moved && typeof moved.content === 'string') moveToNewChat(moved);
                      },
                    })}
                    onStay={() => denyPermission(pendingPermission.controlRequestId)}
                />
              ) : pendingPermission ? (
                <PermissionBanner
                    key={pendingPermission.controlRequestId}
                    permission={pendingPermission}
                    inChildChat={!!childChat}
                    onApprove={(options) => approvePermission(pendingPermission.controlRequestId, options)}
                    onApproveForSession={(options) => approveForSession(pendingPermission.controlRequestId, options)}
                    onApproveEveryChat={(options) => approveForEveryChat(pendingPermission.controlRequestId, options)}
                    onApproveWithRule={(prefix, scope) => approveWithRule(pendingPermission.controlRequestId, prefix, scope)}
                    onDeny={(reason) => denyPermission(pendingPermission.controlRequestId, reason)}
                />
              ) : null}
            </PromptDock>
          )}

        </div>
      </div>
      <MessageNavigator messages={mergedMessages} scrollContainerRef={scrollContainerRef} />
      <ChatFindBar transcript={scrollContainerRef} sessionId={currentSessionId} top={headerHeight} onClosed={handleFindClosed} />
      <QuoteSelectionButton transcript={scrollContainerRef} />
      <NotesKeeper />
      <CanvasWatcher />
      </div>

      <BottomPanelHost projectUnavailable={projectUnavailable} sessionId={currentSessionId} top={headerHeight} end={boardEnd} changes={sessionChanges} partial={hasMoreOlder} loadOlder={loadOlderPages} />

        {/* Input Area */}
        {/* Named so a collapsed review can sit clear of it: the review is drawn
            in a portal and cannot see this from where it is, so it measures it.
            See CHAT_FOOTER_ID. */}
        <div id={CHAT_FOOTER_ID} className="scene-through relative shrink-0 w-full z-10 bg-surface-base">
          {!ledger && <ChatActivityStatus waitingPermission={!!(pendingUserAnswer || pendingPlan || pendingPermission || nativeTasks?.pending.length)} />}
          {showScrollButton && (
              <button
                  onClick={scrollToBottom}
                  className="absolute bottom-full left-1/2 -translate-x-1/2 mb-2 z-20 flex items-center gap-1.5 px-3 py-1.5 bg-surface-raised border border-border-default rounded-full shadow-md text-xs text-text-primary hover:bg-surface-hover transition-colors"
              >
                <ChevronDownIcon className="w-3.5 h-3.5" />
                {t('chatPage.scrollToBottom')}
              </button>
          )}
          <NativeChildRequests />
          {/* Max width and gutters of the composer, so the bar and the card line up. */}
          <div className="mx-auto w-full max-w-column px-4">
            {harness === 'native' && !childChat && <GoalStatusLine goal={goal} />}
            {harness === 'native' && !childChat && <UnattendedDeclines messages={mergedMessages} />}
            {harness === 'native' && !childChat && <IdleCompactionNotice messages={mergedMessages} />}
            {/* Its key must differ from the queue's below: with two siblings of one key React leaves
                copies behind that no click closes. */}
            {harness === 'native' && !childChat && currentSessionId && mergedMessages.length > 0 && (
              <WhereWeLeftOff key={`left-off:${currentSessionId}`} sessionId={currentSessionId} messages={mergedMessages} active={isStreaming || waitingForUser} />
            )}
            {harness === 'native' && <PlanStatusLine plan={plan} active={isStreaming || waitingForUser} />}
            {harness === 'native' && <JournalStatusLine />}
            {harness === 'native' && !summary.place && <NativeProcessesBar />}
            {/* The Ledger view sets the turn's state and the changes on one deck over the composer. */}
            {ledger ? (
              <div data-ledger-deck>
                <ChatActivityStatus waitingPermission={!!(pendingUserAnswer || pendingPlan || pendingPermission || nativeTasks?.pending.length)} />
                {changesBar}
              </div>
            ) : changesBar}
            {/* Right above the composer: these are its own sends, waiting their turn. */}
            <QueueStatusBanner key={`queue:${currentSessionId}`} />
          </div>
          {childChat ? <ChildChatBar parent={childChat} active={isStreaming || waitingForUser} /> : <ChatInput />}
          {summary.folders.length > 0 && <ChatPlaceLine folder={summary.folders[0]} name={summary.environment} />}
          {/* The Ledger view's welcome puts its starters here, under the composer (LedgerWelcome). */}
          {ledger && <div id={LEDGER_WELCOME_SLOT_ID} className="mx-auto w-full max-w-column px-4" />}
        </div>

      {summary.place && (
        <SummaryColumn place={summary.place} top={headerHeight} folders={summary.folders} sessionId={currentSessionId} native={harness === 'native'}
          changes={sessionChanges} partial={hasMoreOlder} loadOlder={loadOlderPages} />
      )}
      {boardShown && <TaskBoard onClose={() => setBoardOpen(false, currentSessionId)} goal={goal} width={board.width} onWidth={board.setWidth}
        docked={board.docked} top={headerHeight} leadChat={childChat ? { rootSessionId: childChat.rootSessionId } : null} />}
      <ChangeExplanationHost top={headerHeight} />
      <BackgroundTasksPanel />
      <ScheduledMessagesPanel />
      <ScheduledMessageEditOverlay />
      {mcpModalOpen && <RuntimeMcpModal runtime={harness} onClose={() => setMcpModalOpen(false)} />}

    </div>
    </ChatHarnessContext.Provider>
  );
}
