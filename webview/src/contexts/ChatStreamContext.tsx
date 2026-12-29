import { createContext, useContext, ReactNode, useEffect, useLayoutEffect, useCallback, useState, useRef, useMemo } from 'react';
import { useLocation, type Location } from 'react-router-dom';
import { useChatStream } from '../hooks/useChatStream';
import type { ContextWindowUsage } from '../hooks/chatStream/types';
import { keepTranscript, transcriptOf, type Transcript } from '../hooks/chatStream/transcripts';
import { useBridgeContext } from './BridgeContext';
import { useSessionContext, type SessionHandoff } from './SessionContext';
import { useCliConfig } from './CliConfigContext';
import { useClaudeSettings } from './ClaudeSettingsContext';
import { LoadedMessageDto, Context, Attachment, SessionState } from '../types';
import { attachmentFromPayload } from '../types/attachment';
import { InputMode, InputModeValues, CLI_FLAG_TO_INPUT_MODE } from '../types/chatInput';
import { isAutoModeAvailable, reconcileSessionModel } from '../types/models';
import { AUTO_CONTINUE_PROMPT, MessageType, UPDATE_INSTALLING_REASON, matchControlRequestCommand } from '@/shared';
import type { EngineEventEnvelope, NativeChatModel } from '@/shared';
import { i18n } from '@/i18n';
import { useControlRequestCommand } from '../hooks/useControlRequestCommand';
import { useRuntimeTask } from '@/components/RuntimeResources/useRuntimeTask';
import { useStoppedMessageReturn } from '../hooks/useStoppedMessageReturn';
import type { HeldMessage, QueuedMessage, RuntimeTask } from '@/shared/runtime-resources';
import type { SendDelivery } from '@/pages/ChatPage/ChatInput/sendDelivery';
import { readKeptPendingSession } from './workspaceParam';
import { draftKeyOf, readDraft } from '@/utils/chatDraft';

/**
 * Whether a reservation made at one place in the history still holds at the place [key] / [state]
 * describe. It holds at the place it was made, and at the place a move of the window led to when the
 * move names the id it keeps (linking a project and saving it as a workspace replaces the place, see
 * KEEP_PENDING_SESSION_KEY): the first send must go out under the id the link was made for, and the
 * prewarmed CLI is that id's. Following a move re-keys the reservation.
 */
function reservationHolds(pending: { id: string; locationKey: string }, key: string, state: unknown): boolean {
  if (pending.locationKey === key) return true;
  if (readKeptPendingSession(state) !== pending.id) return false;
  pending.locationKey = key;
  return true;
}

export interface SendMessageOptions {
  /**
   * Built-in agent only: take the chat's last turn, the send with this message id, out of the
   * conversation the model sees before this send (Regenerate, Edit and resend).
   */
  withdrawMessageId?: string;
  /** Called with the reason when the core or the bridge refuses this send. */
  onRefused?: (error: Error) => void;
  /** The condition this send sets as the chat's goal (`/goal <condition>`). */
  goal?: string;
  /** The built-in model this new chat starts with, in place of the composer's choice. */
  nativeModel?: { profileId: string; model: string };
  /**
   * What to do with this message when it has to wait behind a running reply: `steer` sends it now
   * (the queue bar's Send now), `interrupt` stops the reply and sends it. A refusal leaves the
   * message in the queue, which is where it was anyway.
   */
  delivery?: SendDelivery;
  /** The message held from before a restart that this send brings back (built-in agent). */
  heldMessageId?: string;
}

/**
 * A message the user moved out of the chat it was sent in, from a built-in agent's
 * `offer_new_chat` card: exactly what that send carried, as the core hands it back.
 */
export interface MovedMessage {
  content: string;
  attachments?: unknown[];
  /** The model choice of the chat it came from, when that chat had one of its own. */
  nativeModel?: { profileId: string; model: string };
}

/** SEND_MESSAGE bridge payload */
interface SendMessagePayload {
  [key: string]: unknown;
  sessionId: string;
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
  // The workspace a chat started in. Sent while this window works in one; the
  // backend maps the chat to it on the first send and the chat's own mapping
  // decides from then on, so sending it again later is harmless.
  workspaceId?: string;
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
  /** Messages of a built-in chat that waited when AI Bridge last closed; nothing sends them by itself. */
  heldMessages: HeldMessage[];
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
  /**
   * Send a message held from before a restart (built-in agent), with its attachments and goal, in
   * the permission mode the composer has now. `text` replaces its text (Edit, then Send). Resolves
   * true once the core admitted it, which is when it leaves the held list.
   */
  sendHeldMessage: (held: HeldMessage, text?: string) => Promise<boolean>;
  /**
   * Put text the user wrote into the composer, but only when the composer is empty: nothing typed
   * since is ever overwritten. Resolves false when it was not put there.
   */
  restoreToComposer: (text: string) => boolean;
  /**
   * Open a new chat in this window's folder and send the moved message there as its first
   * message, through the same send as anything typed.
   */
  moveToNewChat: (message: MovedMessage) => void;
  handleSubmit: (e: React.FormEvent | undefined, inputMode: InputMode, attachments?: Attachment[], delivery?: SendDelivery) => Promise<boolean>;
  /**
   * Run a slash command the CLI only accepts as a control_request (#270). Resolves true when the
   * command was admitted (the request was sent, or its text fallback was accepted), false when it
   * was refused: nothing ran, so the caller keeps what the person typed.
   */
  runControlRequestCommand: (command: string, inputMode: InputMode) => Promise<boolean>;
  stop: () => void;
  /** Resume a reply a temporary API failure interrupted, where it stopped. */
  continue: () => void;
  retry: (messageId: string) => void;
  /** Dismiss the stream error banner. */
  clearError: () => void;
  /** Start the CLI ahead of the send while the composer holds a draft. */
  prewarm: () => void;
  /**
   * The id this chat has or will have: the open session's, or the one reserved for
   * the chat's first send. What a project is linked to before that send is
   * addressed with it. Null where there is no project to run in.
   */
  reserveSessionId: () => string | null;

  resetStreamState: () => void;
  // From useChatStream (message manipulation)
  clearMessages: () => void;
  loadMessages: (msgs: LoadedMessageDto[]) => void;
  prependOlderMessages: (msgs: LoadedMessageDto[]) => void;
  prependNativeEvents: (sessionId: string, older: EngineEventEnvelope[]) => void;
  appendMessage: (message: LoadedMessageDto) => void;
  updateMessage: (id: string, updates: Partial<LoadedMessageDto>) => void;

  // Session lifecycle
  systemInit: Record<string, unknown> | null;
  sessionModel: string | null;
  setSessionModel: (model: string | null) => void;
  /**
   * The profile and model this chat's next request will use, as the loaded session reported it.
   * A model picked before the first send lives in `nativeModelChoice` instead.
   */
  nativeModel: NativeChatModel | null;
  setNativeModel: (model: NativeChatModel | null) => void;
  /**
   * The profile and model picked for a chat that has not sent its first message yet. It travels
   * with that send, which stores it in the chat's own metadata, and is then cleared.
   */
  nativeModelChoice: { profileId: string; model: string } | null;
  setNativeModelChoice: (choice: { profileId: string; model: string } | null) => void;
  resetForSessionSwitch: () => void;

  // Context window usage
  contextWindowUsage: ContextWindowUsage | null;
  apiRecoveryStatus: import('../hooks/useChatStream').ApiRecoveryStatus | null;
  /** The CLI's own retries of a failed API request, while they last. */
  apiRetry: import('../hooks/useChatStream').ApiRetryStatus | null;

  // Pagination
  hasMoreOlder: boolean;
  oldestLoadedUuid: string | null;
  setPaginationState: (hasMore: boolean, oldestUuid: string | null) => void;
  /** The chat's history is on its way and this window kept nothing of it: the chat is not empty, only unread. */
  historyPending: boolean;
  setHistoryPending: (pending: boolean) => void;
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

/**
 * Whether a turn is running, or null where there is no chat provider (a card
 * rendered on its own). A tool row that says "running" after the app restarted
 * uses this to know that no run is behind it any more.
 */
export function useChatStreamActiveOrNull(): boolean | null {
  return useContext(ChatStreamContext)?.isStreaming ?? null;
}

/**
 * The model this chat's next request will use, as the loaded session reported it, or null where
 * there is no chat provider or the session named none. The Ledger view's welcome names it.
 */
export function useChatNativeModelOrNull(): string | null {
  return useContext(ChatStreamContext)?.nativeModel?.model ?? null;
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
}

/**
 * ChatStreamProvider receives setInput and inputRef from a sibling provider
 * (ChatInputStateProvider via ChatProviderBridge) so that it does NOT consume
 * ChatInputStateContext. This prevents every keystroke from re-rendering all
 * ChatStreamContext subscribers (e.g. MessageBubble, ChatMessageArea).
 */
export function ChatStreamProvider(props: ChatStreamProviderProps) {
  const { children, setInput, inputRef } = props;
  const bridge = useBridgeContext();
  const session = useSessionContext();
  const {
    task: runtimeTask, pendingTask, pendingTasks, queuedMessages, heldMessages, changedTask: runtimeTaskChange,
    loadError: runtimeTaskError, reloadRuntimeTasks,
  } = useRuntimeTask(session.currentSessionId);
  const runtimeTaskRef = useRef(runtimeTask);
  runtimeTaskRef.current = runtimeTask;
  const queuedMessagesRef = useRef(queuedMessages);
  queuedMessagesRef.current = queuedMessages;
  const isQueued = runtimeTask?.state === 'queued';
  const { controlResponse, refresh: refreshCliConfig } = useCliConfig();
  const { settings: claudeSettings } = useClaudeSettings();

  const [isThinkingExpanded, setIsThinkingExpanded] = useState(false);
  const toggleThinkingExpanded = useCallback(() => setIsThinkingExpanded(prev => !prev), []);
  const [sessionModel, setSessionModel] = useState<string | null>(null);
  const [nativeModel, setNativeModel] = useState<NativeChatModel | null>(null);
  const [nativeModelChoice, setNativeModelChoice] = useState<{ profileId: string; model: string } | null>(null);
  const [hasMoreOlder, setHasMoreOlder] = useState(false);
  const [oldestLoadedUuid, setOldestLoadedUuid] = useState<string | null>(null);

  const [historyPending, setHistoryPending] = useState(session.currentSessionId !== null);

  const setPaginationState = useCallback((hasMore: boolean, oldestUuid: string | null) => {
    setHasMoreOlder(hasMore);
    setOldestLoadedUuid(oldestUuid);
  }, []);

  // Saves the mode from before entering EnterPlanMode (restored on ExitPlanMode)
  const prePlanModeRef = useRef<InputMode | null>(null);
  // The last inputMode sent. Compared with the mode the CLI reports as in effect to detect an auto downgrade.
  const lastSentModeRef = useRef<InputMode | null>(null);

  // Navigation commits asynchronously. Reserve the first id immediately so
  // back-to-back sends from a new composer share the same backend queue. A
  // prewarm reserves it earlier still, before anything was sent, so it is not
  // announced as a session until the first send.
  const pendingNewSessionRef = useRef<{ id: string; locationKey: string; workingDir: string | null; announced: boolean } | null>(null);
  // An empty chat takes the pushes of the chat it is starting and of no other: the window may still
  // be subscribed to the chat it showed before, and that chat may be running.
  const startingSessionId = useCallback(() => pendingNewSessionRef.current?.id ?? null, []);

  // Initialize useChatStream with bridge and callbacks
  const chatStream = useChatStream({
    sessionId: session.currentSessionId,
    startingSessionId,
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
    showMessages: chatStreamShowMessages,
    loadMessages: chatStreamLoadMessages,
    prependOlderMessages: chatStreamPrependOlderMessages,
    prependNativeEvents: chatStreamPrependNativeEvents,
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
  // Settings opens over the chat, so while it is open the place is still the chat's own.
  const shown = useLocation();
  const location: Location = shown.state?.backgroundLocation ?? shown;
  const forkHandoff = location.state as SessionHandoff | null;

  // What the page shows of a chat it moves to, before its history has come: the transcript this
  // window kept of it, or nothing.
  const showKept = useCallback((sessionId: string | null) => {
    const transcript = transcriptOf(sessionId);
    chatStreamShowMessages(transcript?.messages ?? [], transcript?.usage ?? null);
    setNativeModel(transcript?.nativeModel ?? null);
    setHasMoreOlder(transcript?.hasMore ?? false);
    setOldestLoadedUuid(transcript?.oldestUuid ?? null);
    setHistoryPending(sessionId !== null && transcript === undefined);
  }, [chatStreamShowMessages]);

  // In the render that moves to another chat, so the chat before it is not drawn once more under the
  // new one's name. The rest of the switch is SessionLoader's, before the page is painted. The first
  // visit of a chat made here keeps its first message, which is on the page already.
  const [shownSessionId, setShownSessionId] = useState(session.currentSessionId);
  if (shownSessionId !== session.currentSessionId) {
    setShownSessionId(session.currentSessionId);
    if (transcriptOf(session.currentSessionId) || !(session.currentSessionId && session.isNewlyCreatedSession(session.currentSessionId))) {
      showKept(session.currentSessionId);
    } else {
      setHistoryPending(false);
    }
  }

  // The chat on screen is kept as it stands, so it is there at once when the user comes back to it.
  const shownHarness = session.currentSessionHarness;
  useLayoutEffect(() => {
    const id = session.currentSessionId;
    if (!id || shownSessionId !== id || chatStream.messages.length === 0) return;
    keepTranscript(id, {
      messages: chatStream.messages,
      hasMore: hasMoreOlder,
      oldestUuid: oldestLoadedUuid,
      usage: chatStream.contextWindowUsage,
      nativeModel,
      harness: shownHarness,
      at: Date.now(),
    } satisfies Transcript);
  }, [session.currentSessionId, shownSessionId, shownHarness, chatStream.messages, chatStream.contextWindowUsage, hasMoreOlder, oldestLoadedUuid, nativeModel]);

  // Single function that resets all per-session state at once
  const resetForSessionSwitch = useCallback(() => {
    chatStreamResetStreamState();
    showKept(session.currentSessionId);
    // Restore the draft: this chat's, or the new chat's of this folder.
    const draft = readDraft(draftKeyOf(session.currentSessionId, session.workingDirectory));
    // A fork excludes the send it branched from, so that text is handed over and
    // put back in the composer — otherwise the user would have to retype from
    // memory the message they opened the fork to reword. It wins over a stored
    // draft: they asked for this text a moment ago.
    setInput(forkHandoff?.promptText || draft || '');
    setIsThinkingExpanded(false);
    setSessionModel(null);
    setNativeModelChoice(null);
    prePlanModeRef.current = null;
  }, [showKept, chatStreamResetStreamState, setInput, session.currentSessionId, session.workingDirectory, forkHandoff?.promptText]);

  // resetForSessionSwitch is called directly by SessionLoader
  // when currentSessionId changes (URL-driven reactive pattern)

  // Stabilize via ref (avoids useEffect dependency churn)
  const sessionRef = useRef(session);
  sessionRef.current = session;

  // The reservation of a new chat's first id (`pendingNewSessionRef`, declared above) follows the
  // place in the history it was made at.
  const locationKeyRef = useRef(location.key);
  locationKeyRef.current = location.key;
  const locationStateRef = useRef(location.state);
  locationStateRef.current = location.state;
  useEffect(() => {
    const pending = pendingNewSessionRef.current;
    if (!pending) return;
    if (session.currentSessionId || pending.workingDir !== session.workingDirectory || !reservationHolds(pending, location.key, location.state)) {
      pendingNewSessionRef.current = null;
    }
  }, [session.currentSessionId, session.workingDirectory, location.key, location.state]);

  const reservePendingSession = useCallback(() => {
    const current = sessionRef.current;
    const pending = pendingNewSessionRef.current;
    if (pending && pending.workingDir === current.workingDirectory && reservationHolds(pending, locationKeyRef.current, locationStateRef.current)) {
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

  // Stop names its chat, and with no chat to name it asks for nothing: the chat
  // this connection is subscribed to is not always the one on screen (an empty
  // new chat is still subscribed to the chat open before it, and a chat's first
  // send may not have subscribed the connection yet), and a Stop that named none
  // used to end a turn in that other chat.
  const requestStop = useCallback((sessionId: string | undefined) => {
    if (!sessionId) return;
    bridge.send(MessageType.STOP_SESSION, { sessionId }).catch((error) => {
      console.error('[ChatStreamContext] Failed to send interrupt:', error);
    });
  }, [bridge]);

  // Sends the backend has not admitted yet. A Stop pressed right after Enter
  // can reach the backend first, find nothing to stop and be lost, so it is
  // sent again once the send is admitted.
  const admissionsRef = useRef(new Set<{ sessionId: string; stopped: boolean; message: QueuedMessage }>());
  const { track: trackStoppedMessages, drop: dropStoppedMessage } = useStoppedMessageReturn(bridge);

  const sendMessage = useCallback(
    async (content: string, inputMode: InputMode, context?: Context[], attachments?: Attachment[], options?: SendMessageOptions): Promise<boolean> => {
      const { sessionId, isNewSession } = resolveSendSession(content);
      const currentSession = sessionRef.current;

      // Keep an optimistic copy; pending sends appear in the queue banner.
      const userUuid = addUserMessage(content, context, attachments, runtimeTaskRef.current !== null);

      // Record the mode requested this time to detect a downgrade (compared when systemInit arrives).
      lastSentModeRef.current = inputMode;

      const payload: SendMessagePayload = {
        sessionId,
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
        // A model picked before this chat's first message; the backend stores it with the send.
        nativeModel: options?.nativeModel ?? nativeModelChoice ?? undefined,
        workspaceId: currentSession.workspaceId ?? undefined,
        goal: options?.goal,
        withdrawMessageId: options?.withdrawMessageId,
        heldMessageId: options?.heldMessageId,
      };

      // The backend acknowledges admission immediately and broadcasts whether
      // the prompt is queued or running. Queued work has not been sent to Claude.
      const admission = {
        sessionId, stopped: false,
        message: { sessionId, userMessageId: userUuid ?? '', content, attachments: payload.attachments as QueuedMessage['attachments'] },
      };
      admissionsRef.current.add(admission);
      try {
        const response = await bridge.send<{ status?: string; error?: string; reason?: string; taskId?: unknown; queued?: boolean; nativeModel?: NativeChatModel } | undefined>(MessageType.SEND_MESSAGE, payload);
        if (response?.status === 'error') {
          // An update is being installed: nothing was sent, and the draft stays where it is.
          if (response.reason === UPDATE_INSTALLING_REASON) throw new Error(i18n.t('aibridge:updates.refusedSend'));
          throw new Error(response.error || 'The backend rejected the message.');
        }
        // An empty/absent response is not proof that a scheduled message was
        // admitted. Queued work also has a task id and is owned by the backend.
        if (typeof response?.taskId !== 'string' || !response.taskId) {
          throw new Error('The backend did not confirm message admission.');
        }
        // The chat now owns the choice; a later send must not carry a stale one. The admission
        // answers with the choice it stored, so the chip keeps naming where this chat goes.
        if (response.nativeModel) setNativeModel(response.nativeModel);
        setNativeModelChoice(null);
        if (admission.stopped) requestStop(sessionId);
        // It waits behind a running reply and was asked to go now: the queue bar's Send now, or
        // Stop and send. A refusal leaves it queued, which is where a plain send would have put it.
        if (options?.delivery && response.queued === true) {
          const type = options.delivery === 'interrupt' ? MessageType.INTERRUPT_WITH_QUEUED_TASK : MessageType.STEER_QUEUED_TASK;
          bridge.send(type, { taskId: response.taskId }).catch((reason) => {
            console.warn(`[ChatStreamContext] ${type} left the message queued:`, reason);
          });
        }
        return true;
      } catch (error) {
        console.error('[ChatStreamContext] Failed to send message to bridge:', error);
        // A refused send was never queued; the composer keeps it, and a Stop waits for it no longer.
        if (admission.stopped && userUuid) dropStoppedMessage(sessionId, userUuid);
        options?.onRefused?.(error instanceof Error ? error : new Error(String(error)));
        // A refused Regenerate or Edit and resend may already have taken the last turn back, and
        // with it the message from the transcript: hand its text back so it is never only in the
        // journal. A draft the user has typed since is left alone.
        if (options?.withdrawMessageId && content.trim() && !inputRef.current.trim()
          && sessionRef.current.currentSessionId === sessionId) {
          setInput(content);
        }
        // A delayed rejection belongs to the originating chat. Never stop a
        // different session opened while this admission request was pending.
        if (sessionRef.current.currentSessionId === sessionId ||
            (isNewSession && sessionRef.current.currentSessionId === null)) {
          reportSendError(error instanceof Error ? error : new Error(String(error)), userUuid, !!options?.withdrawMessageId);
        }
        return false;
      } finally {
        admissionsRef.current.delete(admission);
      }
    },
    [addUserMessage, bridge, resolveSendSession, sessionModel, nativeModelChoice, reportSendError, requestStop, inputRef, setInput, dropStoppedMessage]
  );

  // Run one of the slash commands the CLI won't take as text over stream-json.
  // Shared by the composer (typed) and the command palette (picked), so both
  // routes press the same button rather than drifting apart.
  //
  // Resolves true when the command was admitted: the control request went to the
  // CLI, or its text fallback was accepted. False when neither was (the core
  // refuses both while an update is being installed): nothing ran, so the caller
  // keeps the draft, and no echo row claims a command that never ran.
  const runControlRequestCommand = useCallback(
    async (command: string, inputMode: InputMode): Promise<boolean> => {
      // Resolve the session the same way sendMessage does, so running a command
      // as the first action in an empty chat starts a CLI instead of finding no
      // stdin and falling back to the text the CLI refuses.
      const { sessionId } = resolveSendSession(command);

      const result = await dispatchControlRequestCommand(command, {
        sessionId,
        workingDir: session.workingDirectory ?? '',
        inputMode,
        model: sessionModel ?? undefined,
      });
      if (!result) return false;
      // Undeliverable request → send as text after all, so the user gets the
      // CLI's own answer rather than nothing at all. That send shows the command
      // as the message it is, and tells the person why when it is refused.
      if (!result.sent) return sendMessage(command, inputMode);

      // Echo the command, but without opening an assistant turn: the CLI answers
      // a control_request with a single control_response and never sends the
      // `result` that ends a turn, so a streaming placeholder would spin forever.
      addCommandEcho(command);
      return true;
    },
    [addCommandEcho, dispatchControlRequestCommand, resolveSendSession, sendMessage, session, sessionModel]
  );

  // handleSubmit: convenience wrapper for form submission.
  // Reads input via inputRef so this callback stays stable across keystrokes
  // — otherwise every key press would invalidate contextValue.
  const handleSubmit = useCallback(
    async (e: React.FormEvent | undefined, inputMode: InputMode, attachments?: Attachment[], delivery?: SendDelivery): Promise<boolean> => {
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
      // The draft is cleared only for a command that was admitted, as for any
      // other send (below): while an update is being installed the core refuses
      // both the request and its text fallback, and what was typed stays.
      const admission = matchControlRequestCommand(trimmedInput)
        ? runControlRequestCommand(trimmedInput, inputMode)
        // A slash command runs differently and is never steered or put first: it waits its turn.
        : sendMessage(trimmedInput, inputMode, undefined, attachments, delivery && !trimmedInput.startsWith('/') ? { delivery } : undefined);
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
    const unadmitted: QueuedMessage[] = [];
    for (const admission of admissionsRef.current) {
      if (admission.sessionId !== sessionId) continue;
      admission.stopped = true;
      if (admission.message.userMessageId) unadmitted.push(admission.message);
    }
    // What this Stop ends and nothing has answered yet goes back to the composer: the running
    // turn (when the core finds the model said nothing), the sends not admitted yet, the queue.
    if (sessionId) {
      const task = runtimeTaskRef.current;
      const running = task && task.sessionId === sessionId && task.state !== 'queued' && task.userMessageId
        ? [task.userMessageId] : [];
      // A send not admitted yet comes back as it was sent if it never starts.
      const queued = [...unadmitted, ...queuedMessagesRef.current.filter(message => message.sessionId === sessionId)];
      const ids = [...new Set([...running, ...queued.map(message => message.userMessageId)])];
      trackStoppedMessages({ sessionId, workingDir: sessionRef.current.workingDirectory ?? '', ids, queued });
    }
    // Send interrupt signal to backend (stdin control_request)
    requestStop(sessionId);
  }, [requestStop, trackStoppedMessages]);

  // A held message goes out like anything typed: same send, same checks, the mode of now.
  const sendHeldMessage = useCallback(
    (held: HeldMessage, text?: string): Promise<boolean> => {
      const attachments = (held.attachments ?? [])
        .map(attachmentFromPayload)
        .filter((attachment): attachment is Attachment => attachment !== null);
      return sendMessage(text ?? held.content, sessionRef.current.inputMode, undefined, attachments, {
        goal: held.goal,
        heldMessageId: held.userMessageId,
      });
    },
    [sendMessage]
  );

  const restoreToComposer = useCallback((text: string): boolean => {
    if (inputRef.current.trim()) return false;
    setInput(text);
    return true;
  }, [inputRef, setInput]);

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
      workspaceId: current.workspaceId ?? undefined,
    }).catch((error) => {
      console.warn('[ChatStreamContext] Prewarm request failed:', error);
    });
  }, [bridge, reservePendingSession, sessionModel]);

  const reserveSessionId = useCallback((): string | null => {
    const current = sessionRef.current;
    if (current.currentSessionId) return current.currentSessionId;
    return current.workingDirectory ? reservePendingSession().id : null;
  }, [reservePendingSession]);

  // continue: send auto-continue message via --resume
  const continueGeneration = useCallback(() => {
    console.log('[ChatStreamContext] Continuing generation via sendMessage');
    chatStreamClearError();
    // The same prompt automatic recovery sends, so the transcript shows it as
    // a resume notice rather than a message the user typed.
    sendMessage(AUTO_CONTINUE_PROMPT, sessionRef.current.inputMode);
  }, [sendMessage, chatStreamClearError]);

  /*
   * A message moved to a new chat waits here while the window opens one in the same folder and
   * environment. It is sent once the empty chat is on screen, so the send starts that chat exactly
   * as a typed first message does: its own row, the queue, the errors and the model chip.
   */
  const movedRef = useRef<{ message: MovedMessage; workingDir: string | null } | null>(null);
  const moveToNewChat = useCallback((message: MovedMessage) => {
    movedRef.current = { message, workingDir: sessionRef.current.workingDirectory };
    sessionRef.current.navigateToNewSession();
  }, []);
  useEffect(() => {
    const moved = movedRef.current;
    if (!moved || session.currentSessionId !== null) return;
    movedRef.current = null;
    // The window went somewhere else meanwhile; the message is still in the chat it came from.
    if (moved.workingDir !== session.workingDirectory) return;
    const attachments = (moved.message.attachments ?? [])
      .map(attachmentFromPayload)
      .filter((attachment): attachment is Attachment => attachment !== null);
    void sendMessage(moved.message.content, sessionRef.current.inputMode, undefined, attachments,
      moved.message.nativeModel ? { nativeModel: moved.message.nativeModel } : undefined);
  }, [session.currentSessionId, session.workingDirectory, sendMessage]);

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
    heldMessages,
    runtimeTaskError,
    reloadRuntimeTasks,
    streamingMessageId: chatStream.streamingMessageId,
    error: chatStream.error,
    authDiagnosis: chatStream.authDiagnosis,

    // Actions
    sendMessage,
    sendHeldMessage,
    restoreToComposer,
    moveToNewChat,
    handleSubmit,
    runControlRequestCommand,
    stop,
    continue: continueGeneration,
    retry,
    clearError: chatStreamClearError,
    prewarm,
    reserveSessionId,

    resetStreamState: chatStreamResetStreamState,

    // Message manipulation
    clearMessages: chatStreamClearMessages,
    loadMessages: chatStreamLoadMessages,
    prependOlderMessages: chatStreamPrependOlderMessages,
    prependNativeEvents: chatStreamPrependNativeEvents,
    appendMessage: chatStreamAppendMessage,
    updateMessage: chatStreamUpdateMessage,

    // Session lifecycle
    systemInit: chatStream.systemInit,
    sessionModel,
    setSessionModel,
    nativeModel,
    setNativeModel,
    nativeModelChoice,
    setNativeModelChoice,
    resetForSessionSwitch,

    // Context window usage
    contextWindowUsage: chatStream.contextWindowUsage,
    apiRecoveryStatus: chatStream.apiRecoveryStatus,
    apiRetry: chatStream.apiRetry,

    // Pagination
    hasMoreOlder,
    oldestLoadedUuid,
    setPaginationState,
    historyPending,
    setHistoryPending,
  }), [
    getMessages,
    chatStream.isStreaming,
    isQueued,
    runtimeTask,
    pendingTask,
    pendingTasks,
    queuedMessages,
    heldMessages,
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
    chatStreamPrependNativeEvents,
    chatStreamAppendMessage,
    chatStreamUpdateMessage,
    sendMessage,
    sendHeldMessage,
    restoreToComposer,
    moveToNewChat,
    handleSubmit,
    runControlRequestCommand,
    stop,
    continueGeneration,
    retry,
    chatStreamClearError,
    prewarm,
    reserveSessionId,
    sessionModel,
    nativeModel,
    nativeModelChoice,
    resetForSessionSwitch,
    hasMoreOlder,
    oldestLoadedUuid,
    setPaginationState,
    historyPending,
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
