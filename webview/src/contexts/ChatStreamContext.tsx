import { createContext, useContext, ReactNode, useEffect, useCallback, useState, useRef, useMemo } from 'react';
import { useLocation } from 'react-router-dom';
import { useChatStream } from '../hooks/useChatStream';
import { useDiffs } from '../hooks/useDiffs';
import { useTools } from '../hooks/useTools';
import { useBridgeContext } from './BridgeContext';
import { useSessionContext, type SessionHandoff } from './SessionContext';
import { useCliConfig } from './CliConfigContext';
import { useClaudeSettings } from './ClaudeSettingsContext';
import { LoadedMessageDto, Context, Attachment, SessionState, type PendingDiff, type ToolUse } from '../types';
import { InputMode, InputModeValues, CLI_FLAG_TO_INPUT_MODE } from '../types/chatInput';
import { isAutoModeAvailable, reconcileSessionModel } from '../types/models';
import { AUTO_CONTINUE_PROMPT, MessageType, matchControlRequestCommand } from '@/shared';
import { useControlRequestCommand } from '../hooks/useControlRequestCommand';
import type { IdeSelectionPayload } from '../hooks/useIdeSelection';
import { injectIdeContext, InjectedSelectionKey } from '../hooks/ideContextTag';
import { useRuntimeTask } from '@/components/RuntimeResources/useRuntimeTask';
import type { QueuedMessage, RuntimeTask } from '@/shared/runtime-resources';
import { SCHEDULED_DELIVERY_USER_EVENT, type ScheduledDeliveryUserDetail } from '@/hooks/useScheduledDelivery/scheduledDeliveryEvent';

interface SendMessageOptions {
  /** Identifies a scheduled delivery locally, without changing provider data. */
  scheduledMessageId?: string;
}

/** SEND_MESSAGE bridge payload */
interface SendMessagePayload {
  [key: string]: unknown;
  sessionId: string;
  isNewSession: boolean;
  content: string;
  attachments?: Array<Record<string, unknown>>;
  context: Context[];
  workingDir: string;
  // The mode to ask a spawning CLI for, via `--permission-mode`. Omitted when
  // nothing has established a mode for this session yet: the backend then passes
  // no flag at all, so the CLI reads its own `permissions.defaultMode`. Handing it
  // the composer's placeholder instead would override that setting, since
  // `--permission-mode default` names the ask-before-edits mode rather than
  // meaning "follow the configured default".
  inputMode?: InputMode;
  // The user-selected model, sent so the backend can spawn the CLI with
  // `--model`. This makes a model change take effect even when the previous
  // process has exited (set_model can't reach a dead process). Omitted when no
  // explicit model is selected (CLI uses its default).
  model?: string;
}

/**
 * Everything the chat stream offers except the messages themselves and the
 * thinking toggle, which have contexts of their own: `messages` changes on every
 * streamed frame, and a component that only needs, say, `stop` or `error` must not
 * re-render that often. Read the messages with {@link useChatStreamMessages}, or
 * {@link ChatStreamContextType.getMessages} when only an action needs them.
 */
interface ChatStreamContextType {
  /** The messages as of now, without subscribing to them. Stable. */
  getMessages: () => LoadedMessageDto[];
  // From useChatStream
  isStreaming: boolean;
  isQueued: boolean;
  isBusy: boolean;
  runtimeTask: RuntimeTask | null;
  pendingTask: RuntimeTask | null;
  pendingTasks: RuntimeTask[];
  queuedMessages: QueuedMessage[];
  /** GET_RUNTIME_TASKS failed; the queue shown may be stale. */
  runtimeTaskError: string | null;
  /** Request the queued tasks again (clears {@link runtimeTaskError} while it runs). */
  reloadRuntimeTasks: () => void;
  streamingMessageId: string | null;
  error: Error | null;
  authDiagnosis: { envApiKeys: string[]; message: string } | null;

  // Actions
  /** Resolves true only after the backend admits the prompt to its task queue. */
  sendMessage: (content: string, inputMode: InputMode, context?: Context[], attachments?: Attachment[], options?: SendMessageOptions) => Promise<boolean>;
  handleSubmit: (e: React.FormEvent | undefined, inputMode: InputMode, attachments?: Attachment[]) => Promise<boolean>;
  /** Run a slash command the CLI only accepts as a control_request (#270). */
  runControlRequestCommand: (command: string, inputMode: InputMode) => void;
  stop: () => void;
  /** Resume a reply a temporary API failure interrupted, where it stopped. */
  continue: () => void;
  retry: (messageId: string) => void;
  /** Dismiss the stream error banner. */
  clearError: () => void;
  /** Start the CLI ahead of the send while the composer holds a draft. */
  prewarm: () => void;

  resetStreamState: () => void;
  // From useChatStream (message manipulation)
  clearMessages: () => void;
  loadMessages: (msgs: LoadedMessageDto[]) => void;
  prependOlderMessages: (msgs: LoadedMessageDto[]) => void;
  appendMessage: (message: LoadedMessageDto) => void;
  updateMessage: (id: string, updates: Partial<LoadedMessageDto>) => void;

  // Subsystems (preserved)
  tools: ReturnType<typeof useTools>;
  diffs: ReturnType<typeof useDiffs>;

  // Session lifecycle
  systemInit: Record<string, unknown> | null;
  sessionModel: string | null;
  setSessionModel: (model: string | null) => void;
  resetForSessionSwitch: () => void;

  // Context window usage
  contextWindowUsage: { totalTokens: number; contextWindow: number; maxOutputTokens: number } | null;
  apiRecoveryStatus: import('../hooks/useChatStream').ApiRecoveryStatus | null;
  /** The CLI's own retries of a failed API request, while they last. */
  apiRetry: import('../hooks/useChatStream').ApiRetryStatus | null;

  // Pagination
  hasMoreOlder: boolean;
  oldestLoadedUuid: string | null;
  setPaginationState: (hasMore: boolean, oldestUuid: string | null) => void;
}

/** Thinking block global expand/collapse state. */
interface ThinkingExpandedContextType {
  isThinkingExpanded: boolean;
  toggleThinkingExpanded: () => void;
}

const ChatStreamContext = createContext<ChatStreamContextType | undefined>(undefined);
const ChatStreamMessagesContext = createContext<LoadedMessageDto[] | undefined>(undefined);
const ThinkingExpandedContext = createContext<ThinkingExpandedContextType | undefined>(undefined);

export function useChatStreamContext() {
  const context = useContext(ChatStreamContext);
  if (!context) {
    throw new Error('useChatStreamContext must be used within a ChatStreamProvider');
  }
  return context;
}

/** The loaded messages. Re-renders on every streamed frame — subscribe only where they are shown. */
export function useChatStreamMessages(): LoadedMessageDto[] {
  const messages = useContext(ChatStreamMessagesContext);
  if (!messages) {
    throw new Error('useChatStreamMessages must be used within a ChatStreamProvider');
  }
  return messages;
}

export function useThinkingExpanded(): ThinkingExpandedContextType {
  const context = useContext(ThinkingExpandedContext);
  if (!context) {
    throw new Error('useThinkingExpanded must be used within a ChatStreamProvider');
  }
  return context;
}

interface ChatStreamProviderProps {
  children: ReactNode;
  setInput: (value: string) => void;
  inputRef: React.MutableRefObject<string>;
  /**
   * Live IDE selection + include toggle, fed by IdeSelectionProvider (a sibling
   * nested below). Read inside sendMessage to prepend the IDE-context tag
   * without re-rendering this provider's consumers on every selection change.
   */
  currentSelectionRef?: React.MutableRefObject<IdeSelectionPayload | null>;
  includeSelectionRef?: React.MutableRefObject<boolean>;
  /**
   * Mirror of the native `respectGitignore` setting. Kept as a ref so sendMessage
   * stays stable across settings changes (no re-render of ChatStream consumers).
   */
  respectGitignoreRef?: React.MutableRefObject<boolean>;
}

/**
 * ChatStreamProvider receives setInput and inputRef from a sibling provider
 * (ChatInputStateProvider via ChatProviderBridge) so that it does NOT consume
 * ChatInputStateContext. This prevents every keystroke from re-rendering all
 * ChatStreamContext subscribers (e.g. MessageBubble, ChatMessageArea).
 */
export function ChatStreamProvider(props: ChatStreamProviderProps) {
  const { children, setInput, inputRef, currentSelectionRef, includeSelectionRef, respectGitignoreRef } = props;
  const bridge = useBridgeContext();
  const session = useSessionContext();
  const {
    task: runtimeTask, pendingTask, pendingTasks, queuedMessages, changedTask: runtimeTaskChange,
    loadError: runtimeTaskError, reloadRuntimeTasks,
  } = useRuntimeTask(session.currentSessionId);
  const runtimeTaskRef = useRef(runtimeTask);
  runtimeTaskRef.current = runtimeTask;
  const isQueued = runtimeTask?.state === 'queued';
  const { controlResponse, refresh: refreshCliConfig } = useCliConfig();
  const { settings: claudeSettings } = useClaudeSettings();
  const tools = useTools();
  const diffs = useDiffs();

  const [isThinkingExpanded, setIsThinkingExpanded] = useState(false);
  const toggleThinkingExpanded = useCallback(() => setIsThinkingExpanded(prev => !prev), []);
  const [sessionModel, setSessionModel] = useState<string | null>(null);
  const [hasMoreOlder, setHasMoreOlder] = useState(false);
  const [oldestLoadedUuid, setOldestLoadedUuid] = useState<string | null>(null);

  const setPaginationState = useCallback((hasMore: boolean, oldestUuid: string | null) => {
    setHasMoreOlder(hasMore);
    setOldestLoadedUuid(oldestUuid);
  }, []);

  // Saves the mode from before entering EnterPlanMode (restored on ExitPlanMode)
  const prePlanModeRef = useRef<InputMode | null>(null);
  // The last inputMode sent. Compared with the mode the CLI reports as in effect to detect an auto downgrade.
  const lastSentModeRef = useRef<InputMode | null>(null);

  // The IDE selection injected on the previous send, so an unchanged context is
  // not re-prepended to every consecutive message (duplicate gate).
  const injectedSelectionRef = useRef<{
    sessionId: string;
    workingDir: string | null;
    lastInjected: InjectedSelectionKey | null;
    nextSequence: number;
    admittedSequence: number;
  } | null>(null);

  // Initialize useChatStream with bridge and callbacks
  const chatStream = useChatStream({
    bridge: {
      isConnected: bridge.isConnected,
      send: bridge.send,
      subscribe: bridge.subscribe,
    },
    onStreamStart: (messageId: string) => {
      console.log('[ChatStreamContext] Stream started:', messageId);
      session.setSessionState(SessionState.Streaming);
    },
    onStreamEnd: (messageId: string) => {
      console.log('[ChatStreamContext] Stream ended:', messageId);
      session.setSessionState(SessionState.Idle);
    },
    onError: (error: Error) => {
      // Admission can precede CLI spawn/stdin failure. The selection may never
      // have reached Claude, so a retry must be allowed to inject it again.
      injectedSelectionRef.current = null;
      console.error('[ChatStreamContext] Stream error:', error);
      session.setSessionState(SessionState.Error);
    },
    onSystemMessage: (data: Record<string, unknown>) => {
      console.log('[ChatStreamContext] System message:', data);
    },
    onControlRequestResult: (result) => {
      // Reloading plugins changes which slash commands and agents exist, so pull
      // the CLI config again — otherwise the palette keeps offering the old set
      // until the next spawn (#270).
      if (result.subtype === 'reload_plugins' && !result.isError) {
        refreshCliConfig().catch((error) => {
          console.error('[ChatStreamContext] Failed to refresh CLI config:', error);
        });
      }
    },
    onToolUseStart: (toolName: string) => {
      if (toolName === 'EnterPlanMode') {
        // Save only if the current mode is not already plan
        if (session.inputMode !== InputModeValues.PLAN) {
          prePlanModeRef.current = session.inputMode;
        }
        session.setInputMode(InputModeValues.PLAN);
      }
      // ExitPlanMode is not handled here.
      // ChatPanel changes the mode when the user chooses approve/reject in AcceptPlanPanel.
    },
  });

  const messagesRef = useRef(chatStream.messages);
  messagesRef.current = chatStream.messages;
  const getMessages = useCallback(() => messagesRef.current, []);

  // Destructure stable callbacks out of chatStream so downstream useCallbacks
  // don't depend on the plain-object chatStream reference (new every render).
  const {
    addUserMessage,
    addCommandEcho,
    clearMessages: chatStreamClearMessages,
    loadMessages: chatStreamLoadMessages,
    prependOlderMessages: chatStreamPrependOlderMessages,
    appendMessage: chatStreamAppendMessage,
    updateMessage: chatStreamUpdateMessage,
    resetStreamState: chatStreamResetStreamState,
    retry: chatStreamRetry,
    stop: chatStreamStop,
    reportSendError,
    clearError: chatStreamClearError,
  } = chatStream;

  useEffect(() => {
    if (runtimeTaskChange && ['cancelled', 'failed'].includes(runtimeTaskChange.state)) {
      injectedSelectionRef.current = null;
      if (!runtimeTask) chatStreamStop();
    }
  }, [runtimeTask, runtimeTaskChange, chatStreamStop]);

  // Runs the slash commands the CLI won't accept as text over stream-json (#270).
  const dispatchControlRequestCommand = useControlRequestCommand(bridge);

  // Auto mode availability: decided by supportsAutoMode, which the CLI provides in the model metadata,
  // plus the admin policy (disableAutoMode). Model names are not hard-coded — the server's combined verdict
  // over model, version, plan and provider arrives in the single supportsAutoMode flag.
  const autoModeAvailable = useMemo(() => {
    const models = controlResponse?.response?.response?.models ?? [];
    // Prefer the running model (sessionModel, reported by systemInit), but before a message is sent (new session)
    // predict from the model the user picked (claudeSettings.model) — so picking haiku before sending applies immediately.
    const currentModel = sessionModel ?? claudeSettings.model;
    return isAutoModeAvailable(models, currentModel, claudeSettings.permissions?.disableAutoMode);
  }, [controlResponse, sessionModel, claudeSettings.model, claudeSettings.permissions?.disableAutoMode]);

  // Plain callbacks of the session context, named so the effects below can list them.
  const { setAutoModeAvailable, syncEffectiveMode, notifyAutoFallback } = session;
  useEffect(() => {
    setAutoModeAvailable(autoModeAvailable);
  }, [autoModeAvailable, setAutoModeAvailable]);

  // Applies the actual model/permission mode reported by systemInit (source of truth).
  // - model: if identified in the catalog, adopt it verbatim (original-data preservation). If not identified,
  //   do not overwrite the existing choice — reading "couldn't recognize it" as "it's the default" silently
  //   discards the model the user picked (#217). reconcileSessionModel makes that decision.
  // - permissionMode: the mode the CLI actually applied. Even if auto was requested, an unsupported CLI
  //   downgrades to default and reports the result here. Align the displayed mode with the truth and,
  //   on a downgrade, show an input banner.
  useEffect(() => {
    if (!chatStream.systemInit) return;
    const init = chatStream.systemInit as Record<string, unknown>;

    const rawModel = (init.model as string | null) ?? null;
    const catalog = controlResponse?.response?.response?.models ?? [];
    setSessionModel((prev) => reconcileSessionModel(rawModel, prev, catalog));

    const pm = init.permissionMode as string | undefined;
    const effectiveMode = pm ? CLI_FLAG_TO_INPUT_MODE[pm] : undefined;
    if (effectiveMode) {
      syncEffectiveMode(effectiveMode);
      if (lastSentModeRef.current === InputModeValues.AUTO && effectiveMode !== InputModeValues.AUTO) {
        notifyAutoFallback();
      }
    }
  }, [chatStream.systemInit, controlResponse, syncEffectiveMode, notifyAutoFallback]);

  // The fork note a send action left on the navigation to this new session
  // (issue #356). Read through a ref so `sendMessage` does not have to list the
  // location among its dependencies and be rebuilt on every navigation.
  const location = useLocation();
  const forkHandoff = location.state as SessionHandoff | null;

  const { clearToolUses } = tools;
  const { clearDiffs } = diffs;

  // Single function that resets all per-session state at once
  const resetForSessionSwitch = useCallback(() => {
    chatStreamClearMessages();
    chatStreamResetStreamState();
    // Restore draft input from cache (tab move/split restoration)
    let draft: string | null = null;
    try {
      draft = session.currentSessionId
        ? localStorage.getItem(`aibridge:draft:${session.currentSessionId}`)
        : null;
    } catch {
      // localStorage may be unavailable in some environments (e.g., tests)
    }
    // A fork excludes the send it branched from, so that text is handed over and
    // put back in the composer — otherwise the user would have to retype from
    // memory the message they opened the fork to reword. It wins over a stored
    // draft: they asked for this text a moment ago, and a session that does not
    // exist yet has no draft of its own.
    setInput(forkHandoff?.promptText || draft || '');
    setIsThinkingExpanded(false);
    setSessionModel(null);
    clearToolUses();
    clearDiffs();
    prePlanModeRef.current = null;
    injectedSelectionRef.current = null;
    setHasMoreOlder(false);
    setOldestLoadedUuid(null);
  }, [chatStreamClearMessages, chatStreamResetStreamState, setInput, clearToolUses, clearDiffs, session.currentSessionId, forkHandoff?.promptText]);

  // resetForSessionSwitch is called directly by SessionLoader
  // when currentSessionId changes (URL-driven reactive pattern)

  // Stabilize via ref (avoids useEffect dependency churn)
  const toolsRef = useRef(tools);
  const diffsRef = useRef(diffs);
  const sessionRef = useRef(session);
  toolsRef.current = tools;
  diffsRef.current = diffs;
  sessionRef.current = session;

  // Navigation commits asynchronously. Reserve the first id immediately so
  // back-to-back sends from a new composer share the same backend queue. A
  // prewarm reserves it earlier still, before anything was sent, so it is not
  // announced as a session until the first send.
  const pendingNewSessionRef = useRef<{ id: string; locationKey: string; workingDir: string | null; announced: boolean } | null>(null);
  const locationKeyRef = useRef(location.key);
  locationKeyRef.current = location.key;
  useEffect(() => {
    const pending = pendingNewSessionRef.current;
    if (pending && (session.currentSessionId || pending.locationKey !== location.key || pending.workingDir !== session.workingDirectory)) {
      pendingNewSessionRef.current = null;
    }
  }, [session.currentSessionId, session.workingDirectory, location.key]);

  const reservePendingSession = useCallback(() => {
    const current = sessionRef.current;
    const pending = pendingNewSessionRef.current;
    if (pending && pending.locationKey === locationKeyRef.current && pending.workingDir === current.workingDirectory) {
      return pending;
    }
    const reserved = { id: crypto.randomUUID(), locationKey: locationKeyRef.current, workingDir: current.workingDirectory, announced: false };
    pendingNewSessionRef.current = reserved;
    return reserved;
  }, []);

  const resolveSendSession = useCallback((content: string) => {
    const current = sessionRef.current;
    if (current.currentSessionId) return { sessionId: current.currentSessionId, isNewSession: false };
    const pending = reservePendingSession();
    if (pending.announced) return { sessionId: pending.id, isNewSession: false };
    pending.announced = true;
    current.addNewSession(pending.id, content);
    return { sessionId: pending.id, isNewSession: true };
  }, [reservePendingSession]);


  // Subscribe to bridge events for tools and diffs
  const { isConnected: bridgeConnected, subscribe: bridgeSubscribe } = bridge;
  useEffect(() => {
    if (!bridgeConnected) return;

    const unsubscribeToolUse = bridgeSubscribe(MessageType.TOOL_USE, (message: IPCMessage) => {
      console.log('[ChatStreamContext] TOOL_USE received:', message.payload);
      toolsRef.current.addToolUse(message.payload as unknown as Omit<ToolUse, 'status'>);
      sessionRef.current.setSessionState(SessionState.WaitingPermission);
    });

    const unsubscribeDiff = bridgeSubscribe(MessageType.DIFF_PROPOSED, (message: IPCMessage) => {
      console.log('[ChatStreamContext] DIFF_PROPOSED received:', message.payload);
      diffsRef.current.addDiff(message.payload as unknown as Omit<PendingDiff, 'status'>);
      sessionRef.current.setSessionState(SessionState.HasDiff);
    });

    return () => {
      unsubscribeToolUse();
      unsubscribeDiff();
    };
  }, [bridgeConnected, bridgeSubscribe]);

  // sendMessage: add to local state + send to backend (or queue if streaming)
  /*
   * Put the forked send back in the composer.
   *
   * Separate from the session-switch reset even though that also seeds the
   * composer: the reset runs off `currentSessionId`, and a fork changes the id
   * and the navigation state in the same commit, so which of the two the reset
   * sees is a race. This runs off the state alone and wins it either way.
   */
  useEffect(() => {
    if (forkHandoff?.promptText) setInput(forkHandoff.promptText);
  }, [forkHandoff?.promptText, setInput]);

  // Stop names its chat: a chat's first send may not have subscribed this
  // connection to it yet.
  const requestStop = useCallback((sessionId: string | undefined) => {
    bridge.send(MessageType.STOP_SESSION, sessionId ? { sessionId } : {}).catch((error) => {
      console.error('[ChatStreamContext] Failed to send interrupt:', error);
    });
  }, [bridge]);

  // Sends the backend has not admitted yet. A Stop pressed right after Enter
  // can reach the backend first, find nothing to stop and be lost, so it is
  // sent again once the send is admitted.
  const admissionsRef = useRef(new Set<{ sessionId: string; stopped: boolean }>());

  const sendMessage = useCallback(
    async (content: string, inputMode: InputMode, context?: Context[], attachments?: Attachment[], options?: SendMessageOptions): Promise<boolean> => {
      const { sessionId, isNewSession } = resolveSendSession(content);
      const currentSession = sessionRef.current;
      if (injectedSelectionRef.current?.sessionId !== sessionId || injectedSelectionRef.current?.workingDir !== currentSession.workingDirectory) {
        injectedSelectionRef.current = {
          sessionId, workingDir: currentSession.workingDirectory,
          lastInjected: null, nextSequence: 0, admittedSequence: 0,
        };
      }
      const selectionScope = injectedSelectionRef.current;
      const selectionSequence = ++selectionScope.nextSequence;

      // Prepend the IDE-context tag (open file / selection) when the toggle is on
      // and a selection is available. parseUserContent() turns the tag back into a
      // context chip in the UI bubble, while the CLI sees the same hint. Gated on
      // slash commands and duplicate selections inside injectIdeContext.
      const { content: injectedContent, injected } = injectIdeContext({
        content,
        selection: currentSelectionRef?.current ?? null,
        // Absent ref → treat as excluded, mirroring the pre-settings chip state.
        includeSelection: includeSelectionRef?.current ?? false,
        lastInjected: selectionScope.lastInjected,
        respectGitignore: respectGitignoreRef?.current ?? false,
      });
      content = injectedContent;

      // Keep an optimistic copy; pending sends appear in the queue banner.
      const userUuid = addUserMessage(content, context, attachments, runtimeTaskRef.current !== null);
      if (userUuid && options?.scheduledMessageId) {
        // Emit synchronously before SEND admission. Its optimistic row and a
        // fast rejection may render together; consumers must identify this
        // exact row rather than mistaking a later manual message for it.
        window.dispatchEvent(new CustomEvent<ScheduledDeliveryUserDetail>(SCHEDULED_DELIVERY_USER_EVENT, {
          detail: { sessionId, scheduleId: options.scheduledMessageId, userUuid },
        }));
      }

      // Record the mode requested this time to detect a downgrade (compared when systemInit arrives).
      lastSentModeRef.current = inputMode;

      const payload: SendMessagePayload = {
        sessionId,
        isNewSession,
        content,
        userMessageId: userUuid,
        attachments: attachments?.map(a => ({ ...a.toPayload() })),
        context: context || [],
        workingDir: currentSession.workingDirectory ?? '',
        // The mode to ask the CLI for — omitted while nothing has established one,
        // so the CLI reads its own settings instead of being handed the composer's
        // placeholder. `--permission-mode default` means "ask before edits", not
        // "follow settings", so passing it would override the user's configured
        // default with the strictest mode.
        inputMode: currentSession.requestedInputMode ?? undefined,
        model: sessionModel ?? undefined,
      };

      // The backend acknowledges admission immediately and broadcasts whether
      // the prompt is queued or running. Queued work has not been sent to Claude.
      const admission = { sessionId, stopped: false };
      admissionsRef.current.add(admission);
      try {
        const response = await bridge.send<{ status?: string; error?: string; taskId?: unknown; queued?: boolean } | undefined>(MessageType.SEND_MESSAGE, payload);
        if (response?.status === 'error') {
          throw new Error(response.error || 'The backend rejected the message.');
        }
        // An empty/absent response is not proof that a scheduled message was
        // admitted. Queued work also has a task id and is owned by the backend.
        if (typeof response?.taskId !== 'string' || !response.taskId) {
          throw new Error('The backend did not confirm message admission.');
        }
        // Rejected sends did not deliver this context. An older delayed ACK
        // must not overwrite a newer selection or a different chat's scope.
        // Queued admission is not delivery: cancellation can still discard it.
        // Include the context conservatively until a send starts immediately.
        if (injected && response.queued !== true && injectedSelectionRef.current === selectionScope && selectionSequence > selectionScope.admittedSequence) {
          selectionScope.lastInjected = injected;
          selectionScope.admittedSequence = selectionSequence;
        }
        if (admission.stopped) requestStop(sessionId);
        return true;
      } catch (error) {
        console.error('[ChatStreamContext] Failed to send message to bridge:', error);
        // A delayed rejection belongs to the originating chat. Never stop a
        // different session opened while this admission request was pending.
        if (sessionRef.current.currentSessionId === sessionId ||
            (isNewSession && sessionRef.current.currentSessionId === null)) {
          reportSendError(error instanceof Error ? error : new Error(String(error)), userUuid);
        }
        return false;
      } finally {
        admissionsRef.current.delete(admission);
      }
    },
    [addUserMessage, bridge, resolveSendSession, sessionModel, reportSendError, requestStop, currentSelectionRef, includeSelectionRef, respectGitignoreRef]
  );

  // Run one of the slash commands the CLI won't take as text over stream-json.
  // Shared by the composer (typed) and the command palette (picked), so both
  // routes press the same button rather than drifting apart.
  const runControlRequestCommand = useCallback(
    (command: string, inputMode: InputMode) => {
      // Echo the command, but without opening an assistant turn: the CLI answers
      // a control_request with a single control_response and never sends the
      // `result` that ends a turn, so a streaming placeholder would spin forever.
      addCommandEcho(command);

      // Resolve the session the same way sendMessage does, so running a command
      // as the first action in an empty chat starts a CLI instead of finding no
      // stdin and falling back to the text the CLI refuses.
      const { sessionId } = resolveSendSession(command);

      // Undeliverable request → send as text after all, so the user gets the
      // CLI's own answer rather than nothing at all.
      dispatchControlRequestCommand(command, {
        sessionId,
        workingDir: session.workingDirectory ?? '',
        inputMode,
        model: sessionModel ?? undefined,
      }).then((result) => {
        if (result && !result.sent) sendMessage(command, inputMode);
      });
    },
    [addCommandEcho, dispatchControlRequestCommand, resolveSendSession, sendMessage, session, sessionModel]
  );

  // handleSubmit: convenience wrapper for form submission.
  // Reads input via inputRef so this callback stays stable across keystrokes
  // — otherwise every key press would invalidate contextValue.
  const handleSubmit = useCallback(
    async (e: React.FormEvent | undefined, inputMode: InputMode, attachments?: Attachment[]): Promise<boolean> => {
      if (e) e.preventDefault();
      const submittedInput = inputRef.current;
      const trimmedInput = submittedInput.trim();
      if (!trimmedInput && (!attachments || attachments.length === 0)) return false;
      // `/reload-plugins` and `/btw` are missing from the CLI's command list in a
      // stream-json session and are answered with "isn't available in this
      // environment" when sent as text, so run them over the control_request the
      // CLI accepts for the same work instead (#270). Anything else — including
      // `/context` and `/usage`, which the CLI does list for us — falls through
      // to normal delivery untouched.
      if (matchControlRequestCommand(trimmedInput)) {
        runControlRequestCommand(trimmedInput, inputMode);
        setInput('');
        return true;
      }
      const admission = sendMessage(trimmedInput, inputMode, undefined, attachments);
      const sessionId = sessionRef.current.currentSessionId ?? pendingNewSessionRef.current?.id;
      const accepted = await admission;
      // Keep rejected drafts intact; a late ACK must not erase newer typing or
      // the draft of a different conversation opened while admission was pending.
      if (accepted && inputRef.current === submittedInput
        && (sessionRef.current.currentSessionId === sessionId
          || pendingNewSessionRef.current?.id === sessionId)) {
        setInput('');
      }
      return accepted;
    },
    [inputRef, runControlRequestCommand, sendMessage, setInput]
  );

  // stop: sends a stdin interrupt to the backend.
  // Explicit Stop cancels both the active turn and this session's pending send.
  // Local state (streaming, sessionState) updates naturally from the CLI's stream events.
  const stop = useCallback(() => {
    console.log('[ChatStreamContext] Sending interrupt to backend');
    const sessionId = sessionRef.current.currentSessionId ?? pendingNewSessionRef.current?.id;
    for (const admission of admissionsRef.current) {
      if (admission.sessionId === sessionId) admission.stopped = true;
    }
    // Send interrupt signal to backend (stdin control_request)
    requestStop(sessionId);
  }, [requestStop]);

  // Start this chat's CLI while the user types, so the send skips its startup.
  // Best effort: the backend ignores it when a CLI is alive or a send is under
  // way, and the send starts the CLI itself whenever this did not.
  const prewarm = useCallback(() => {
    const current = sessionRef.current;
    if (!bridge.isConnected || !current.workingDirectory) return;
    bridge.send(MessageType.PREWARM_SESSION, {
      sessionId: current.currentSessionId ?? reservePendingSession().id,
      workingDir: current.workingDirectory,
      inputMode: current.requestedInputMode ?? undefined,
      model: sessionModel ?? undefined,
    }).catch((error) => {
      console.warn('[ChatStreamContext] Prewarm request failed:', error);
    });
  }, [bridge, reservePendingSession, sessionModel]);

  // continue: send auto-continue message via --resume
  const continueGeneration = useCallback(() => {
    console.log('[ChatStreamContext] Continuing generation via sendMessage');
    chatStreamClearError();
    // The same prompt automatic recovery sends, so the transcript shows it as
    // a resume notice rather than a message the user typed.
    sendMessage(AUTO_CONTINUE_PROMPT, sessionRef.current.inputMode);
  }, [sendMessage, chatStreamClearError]);

  // retry: delegate to chatStream
  const retry = useCallback(
    (messageId: string) => {
      console.log('[ChatStreamContext] Retrying message:', messageId);
      chatStreamRetry(messageId);
    },
    [chatStreamRetry]
  );

  // Memoize contextValue so consumers don't re-render unless one of the
  // tracked dependencies actually changes. Input/setInput are no longer
  // part of this context — they live in ChatInputStateContext. Every
  // dependency must keep its identity while a reply streams (state, or a
  // callback/memo that does not depend on the messages), or this value
  // changes on every frame and so does every consumer.
  const contextValue: ChatStreamContextType = useMemo(() => ({
    getMessages,
    // From useChatStream
    isStreaming: chatStream.isStreaming && !isQueued,
    isQueued,
    isBusy: chatStream.isStreaming || runtimeTask !== null,
    runtimeTask,
    pendingTask,
    pendingTasks,
    queuedMessages,
    runtimeTaskError,
    reloadRuntimeTasks,
    streamingMessageId: chatStream.streamingMessageId,
    error: chatStream.error,
    authDiagnosis: chatStream.authDiagnosis,

    // Actions
    sendMessage,
    handleSubmit,
    runControlRequestCommand,
    stop,
    continue: continueGeneration,
    retry,
    clearError: chatStreamClearError,
    prewarm,

    resetStreamState: chatStreamResetStreamState,

    // Message manipulation
    clearMessages: chatStreamClearMessages,
    loadMessages: chatStreamLoadMessages,
    prependOlderMessages: chatStreamPrependOlderMessages,
    appendMessage: chatStreamAppendMessage,
    updateMessage: chatStreamUpdateMessage,

    // Subsystems
    tools,
    diffs,

    // Session lifecycle
    systemInit: chatStream.systemInit,
    sessionModel,
    setSessionModel,
    resetForSessionSwitch,

    // Context window usage
    contextWindowUsage: chatStream.contextWindowUsage,
    apiRecoveryStatus: chatStream.apiRecoveryStatus,
    apiRetry: chatStream.apiRetry,

    // Pagination
    hasMoreOlder,
    oldestLoadedUuid,
    setPaginationState,
  }), [
    getMessages,
    chatStream.isStreaming,
    isQueued,
    runtimeTask,
    pendingTask,
    pendingTasks,
    queuedMessages,
    runtimeTaskError,
    reloadRuntimeTasks,
    chatStream.streamingMessageId,
    chatStream.error,
    chatStream.authDiagnosis,
    chatStream.systemInit,
    chatStream.contextWindowUsage,
    chatStream.apiRecoveryStatus,
    chatStream.apiRetry,
    chatStreamResetStreamState,
    chatStreamClearMessages,
    chatStreamLoadMessages,
    chatStreamPrependOlderMessages,
    chatStreamAppendMessage,
    chatStreamUpdateMessage,
    sendMessage,
    handleSubmit,
    runControlRequestCommand,
    stop,
    continueGeneration,
    retry,
    chatStreamClearError,
    prewarm,
    tools,
    diffs,
    sessionModel,
    resetForSessionSwitch,
    hasMoreOlder,
    oldestLoadedUuid,
    setPaginationState,
  ]);

  const thinkingExpandedValue = useMemo(
    () => ({ isThinkingExpanded, toggleThinkingExpanded }),
    [isThinkingExpanded, toggleThinkingExpanded],
  );

  return (
    <ChatStreamContext.Provider value={contextValue}>
      <ChatStreamMessagesContext.Provider value={chatStream.messages}>
        <ThinkingExpandedContext.Provider value={thinkingExpandedValue}>
          {children}
        </ThinkingExpandedContext.Provider>
      </ChatStreamMessagesContext.Provider>
    </ChatStreamContext.Provider>
  );
}
