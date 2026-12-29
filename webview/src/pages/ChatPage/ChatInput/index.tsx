import { memo, useCallback, useEffect, useMemo, useRef, useId, KeyboardEvent, useState, type ClipboardEvent as ReactClipboardEvent, type DragEvent as ReactDragEvent } from 'react';
import { ChevronUpIcon, MinusIcon, PencilSquareIcon } from '@heroicons/react/20/solid';
import { useComposerLabels } from './composerLabels';
import { useLedgerView } from '@/hooks/useLedgerView';
import { CommandPalettePanel } from '@/commandPalette/ui/CommandPalettePanel';
import { useCommandPalette } from '@/commandPalette/hooks/useCommandPalette';
import { INPUT_MODES } from '../../../types/chatInput';
import { InputModeTag } from './InputModeTag';
import { ModeSelectPanel } from './ModeSelectPanel';
import { ScheduleSendPopover } from './ScheduleSendPopover';
import { ActionButtons } from './ActionButtons';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { useChatInputFocus } from '../../../contexts/ChatInputFocusContext';
import { useInputHistory } from './hooks/useInputHistory';
import { usePromptSuggestion } from './hooks/usePromptSuggestion';
import { ImproveMessageButton, ImproveMessageNote, useImproveMessage } from '../assist/ImproveMessage';
import { useAssistReady } from '../assist/useAssistReady';
import { useSessionContext } from '@/contexts/SessionContext';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useChatInputState } from '@/contexts/ChatInputStateContext';
import { useBackgroundTaskActions } from '@/hooks/useBackgroundTaskActions';
import { EscapeStreak } from './hooks/escapeStreak';
import { useOpenerPress } from './hooks/useOpenerPress';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useAttachments } from './hooks/useAttachments';
import { useDraftAttachments } from './hooks/useDraftAttachments';
import { isLargePaste, useLargePaste } from './hooks/useLargePaste';
import { useNativeImageInput } from './hooks/useNativeImagesEnabled';
import { useDesktopDropHighlight } from './hooks/useDesktopDropHighlight';
import { clipboardCarriesImage } from './clipboardCarriesImage';
import { AttachmentPreview } from './AttachmentPreview';
import { ContextWindowTag } from './ContextWindowTag';
import { DragOverlay } from './DragOverlay';
import { AttachMenu } from './AttachMenu';
import { ModelSwitchOverlay, SWITCH_MODEL_EVENT } from '@/pages/ChatPage/ModelSwitchOverlay';
import { NativeModelPicker } from './NativeModelPicker';
import { TeamHint, TeamPicker } from './TeamPicker';
import { ChatAgentNotice } from './ChatAgentNotice';
import { ChatAgentMissingNotice } from './ChatAgentMissingNotice';
import { FileSuggestionTrustNotice } from './FileSuggestionTrustNotice';
import { ModelTag } from './ModelTag';
import { PromptMenu } from './PromptMenu';
import { EffortChip } from './EffortChip';
import { EFFORT_CYCLE_EVENT } from '@/commandPalette/sections/model/EffortItem';
import { THINKING_TOGGLE_EVENT } from '@/commandPalette/sections/model/ThinkingItem';
import { OPEN_SESSION_DROPDOWN_EVENT, OPEN_SCHEDULE_SEND_EVENT } from '@/commandPalette/sections/context/items';
import { useClaudeSettings } from '@/contexts/ClaudeSettingsContext';
import { useSettings } from '@/contexts/SettingsContext';
import { useEffort } from '@/hooks/useEffort';
import { useMention, type LinkOutcome } from './hooks/useMention';
import { useWorkspacesOrNull } from '@/contexts/WorkspacesContext';
import { buildLinkProjectInput } from '@/workspaces/linkRequest';
import type { WorkspaceProject } from '@/workspaces/types';
import { AttachmentType, FileAttachment, ImageAttachment, attachmentFromPayload, isTeamAttachment, type Attachment } from '@/types';
import { MentionDropdown } from './MentionDropdown';
import { isMobile } from '@/config/environment';
import { shouldSubmitOnEnter } from './shouldSubmitOnEnter';
import { deliveryFor, isAltEnterSend, type SendDelivery } from './sendDelivery';
import { escapeIsOwnedElsewhere } from './escapeOwner';
import { COMPOSER_ATTRIBUTE, isInOpenLayer, useEscapeLayer } from '@/components/escapeLayer';
import { isComposerLocked } from './composerLock';
import { arrowRecallsHistory } from './caretAtEdge';
import { basename } from './basename';
import { RichInput } from './RichInput';
import { useIMEComposition } from './RichInput/useIMEComposition';
import { insertNewlineAtCursor } from './RichInput/insertNewlineAtCursor';
import { InputBanner } from '../InputBanner';
import { getCaretOffset, setCaretOffset, CaretDirection } from '@/utils/domSelection';
import { MessageType } from '@/shared';
import { useTranslation } from '@/i18n';
import { agentName, useChatHarness } from '@/hooks/useChatHarness';
import { useEngineCapabilities } from '@/hooks/useEngineCapabilities';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { Tooltip } from '@/components/Tooltip';
import { draftKeyOf } from '@/utils/chatDraft';
import { INSERT_INTO_COMPOSER_EVENT, PENDING_COMPOSER_TEXT_EVENT, PENDING_FIRST_MESSAGE_EVENT, PENDING_TEAM_EVENT, RESTORE_TO_COMPOSER_EVENT, SET_COMPOSER_DRAFT_EVENT, appendToDraft, pendingComposerTextIsForAnyAgent, prependToDraft, putBeforeDraft, takePendingComposerText, takePendingFirstMessage, takePendingTeam, type InsertIntoComposerDetail, type RestoreToComposerDetail, type SetComposerDraftDetail } from './composerEvents';
import { markStartup } from '@/performance/startupDiagnostics';
import { OPEN_COMPOSER_PANEL_EVENT, takeComposerPanelRequest } from './composerPanelRequest';
import { DictationButton } from './dictation/DictationButton';
import { useDictation } from './dictation/useDictation';
import { spliceDictated } from './dictation/spliceDictated';

/** How long a draft must sit before Claude is started for it. */
const PREWARM_AFTER_TYPING_MS = 400;

interface NativeDropEntry {
  path: string;
  type: 'file' | 'folder';
}

// Memoized: it takes no props, and the chat page that renders it re-renders on
// every streamed frame. Everything it shows comes from contexts and hooks.
export const ChatInput = memo(function ChatInput() {
  const { t } = useTranslation('chat');
  // The Ledger view's margin beside the composer names the record it will write.
  const ledger = useLedgerView();
  const { t: tw } = useTranslation('workspaces');
  const harness = useChatHarness();
  const agent = agentName(harness);
  const { controlResponse } = useCliConfig();
  const capabilities = useEngineCapabilities(controlResponse?.response.response.capabilities);
  const { textareaRef, isCollapsed, setCollapsed, focus: focusComposer, toWaitingCard, takeKeyboard } = useChatInputFocus();
  const labels = useComposerLabels();
  const composerId = useId();
  const { currentSessionId, isNewlyCreatedSession, sessionState, workingDirectory, inputMode: mode, cycleInputMode: cycleMode, setInputMode, availableModes, autoFallbackNotice, dismissAutoFallback } = useSessionContext();
  const chatStream = useChatStreamContext();
  const { handleSubmit: onSubmit, isStreaming, isBusy, stop: onStop } = chatStream;
  // A built-in chat's Stop ends the children its turn started too, and says so.
  const nativeGroup = useNativeTasks()?.group;
  const stopLabel = t(nativeGroup && !['completed', 'failed', 'cancelled', 'interrupted'].includes(nativeGroup.status)
    ? 'delegation.stopAll' : 'chatInput.actionButtons.stopGenerating');
  const { input: value, setInput: onChange } = useChatInputState();
  const valueRef = useRef(value);
  valueRef.current = value;
  // The first Up press of a session loads its history; the prompt shows when the
  // page lands, unless the composer was edited in the meantime.
  const recallLoadedPrompt = useCallback((text: string, draft: string) => {
    if (valueRef.current !== draft) return false;
    onChange(text);
    requestAnimationFrame(() => {
      const target = textareaRef.current;
      if (target) setCaretOffset(target, 0);
    });
    return true;
  }, [onChange, textareaRef]);
  const inputHistory = useInputHistory({ workingDirectory, sessionId: currentSessionId, onRecall: recallLoadedPrompt });
  const { pushToHistory, navigateUp, navigateDown, resetHistory } = inputHistory;
  const { confirmDialog, confirm } = useConfirmDialog();

  const bridge = useBridgeContext();
  const { subscribe } = bridge;
  // The built-in agent can always attach text files; images follow the exact profile's flag.
  const nativeImageInput = useNativeImageInput(harness === 'native');
  const nativeImagesEnabled = nativeImageInput.enabled;
  // Whether `imagesEnabled` is the answer and not a guess yet.
  const imagesKnown = harness !== 'native' || nativeImageInput.known;
  const imagesEnabled = harness === 'native' ? nativeImagesEnabled : capabilities.attachments;
  const attachmentsEnabled = harness === 'native' ? true : capabilities.attachments;
  const [isFocused, setIsFocused] = useState(false);
  // Known path tokens (e.g. `src/file.ts`) inserted by an @-mention, highlighted as chips in the
  // composer. Reset on submit and session switch (where `value` returns to '').
  const [pathTokens, setPathTokens] = useState<string[]>([]);

  const {
    attachments,
    addImageAttachment,
    addFileAttachment,
    addFolderAttachment,
    addTeamAttachment,
    removeTeamAttachment,
    removeAttachment,
    clearAttachments,
    restoreAttachments,
    error: attachmentError,
    isDragOver,
    handlePaste,
    handleDrop,
    setIsDragOver,
  } = useAttachments({ enabled: attachmentsEnabled, imagesEnabled });
  const teamAttachment = useMemo(() => attachments.find(isTeamAttachment), [attachments]);
  // A pick made while this composer is already on screen (the palette, from a chat) arrives as an
  // event; so does text another page left for a new chat.
  const [pendingTeamTick, setPendingTeamTick] = useState(0);
  useEffect(() => {
    const onPending = () => setPendingTeamTick((tick) => tick + 1);
    window.addEventListener(PENDING_TEAM_EVENT, onPending);
    window.addEventListener(PENDING_COMPOSER_TEXT_EVENT, onPending);
    window.addEventListener(PENDING_FIRST_MESSAGE_EVENT, onPending);
    return () => {
      window.removeEventListener(PENDING_TEAM_EVENT, onPending);
      window.removeEventListener(PENDING_COMPOSER_TEXT_EVENT, onPending);
      window.removeEventListener(PENDING_FIRST_MESSAGE_EVENT, onPending);
    };
  }, []);
  const { loadedKey: loadedDraftKey } = useDraftAttachments({
    sessionId: currentSessionId,
    workingDirectory,
    isNewlyCreatedSession,
    attachments,
    restoreAttachments,
    clearAttachments,
  });
  // A team picked on the Teams page or in the palette waits for the composer of a new chat. It is taken
  // only there, and only once that chat's saved chips are back, so they cannot replace it; a chat that
  // already exists, or one not on the built-in agent, leaves it, and it lapses.
  const newChatDraftKey = draftKeyOf(null, workingDirectory);
  useEffect(() => {
    if (harness !== 'native' || currentSessionId !== null || loadedDraftKey !== newChatDraftKey) return;
    const pending = takePendingTeam();
    if (!pending) return;
    addTeamAttachment(pending.id, pending.name);
    focusComposer();
    // The callbacks are stable; the pick is applied when the new chat's draft is ready or a pick arrives.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [harness, currentSessionId, loadedDraftKey, newChatDraftKey, pendingTeamTick]);

  // Keep the editor mounted when folded, preserving native undo, draft and
  // attachments. New external input (Alt+K, file drop, command) reveals it.
  const previousDraft = useRef({ value, attachments: attachments.length });
  useEffect(() => {
    if ((value !== previousDraft.current.value && value.trim()) || attachments.length > previousDraft.current.attachments || isDragOver) {
      setCollapsed(false);
    }
    previousDraft.current = { value, attachments: attachments.length };
  }, [value, attachments.length, isDragOver, setCollapsed]);

  const {
    settings: claudeSettings,
    updateSetting: updateClaudeSetting,
  } = useClaudeSettings();
  // useCtrlEnterToSend + focusInputOnEditorContext migrated to the app settings.
  const { settings: appSettings } = useSettings();
  const { cycle: cycleEffort, isSaving: isEffortSaving, error: effortError } = useEffort();
  const [showAttachMenu, setShowAttachMenu] = useState(false);
  const [showModelSwitch, setShowModelSwitch] = useState(false);
  const [modelSwitchQuery, setModelSwitchQuery] = useState<string | null>(null);
  const [showModePanel, setShowModePanel] = useState(false);
  const modePanelRef = useRef<HTMLDivElement>(null);
  const [showSchedulePopover, setShowSchedulePopover] = useState(false);
  const attachPress = useOpenerPress(showAttachMenu, () => setShowAttachMenu(prev => !prev));

  // Each of these takes Escape for itself while open; the question waiting in the
  // stream stands aside for them (see escapeLayer). The model picker and the
  // effort list announce themselves.
  useEscapeLayer(showAttachMenu || showModePanel || showSchedulePopover);

  useEffect(() => {
    if (showAttachMenu || showModelSwitch || showModePanel || showSchedulePopover) setCollapsed(false);
  }, [showAttachMenu, showModelSwitch, showModePanel, showSchedulePopover, setCollapsed]);

  // A list over the composer that closes hands the keyboard on. Not on a touch screen, where that
  // would bring up the on-screen keyboard over the chat.
  const returnKeyboard = useCallback(() => {
    if (window.matchMedia?.('(hover: none)')?.matches) return;
    // A terminal takes the keyboard at the very press that closes the list, and keeps it.
    const at = document.activeElement;
    if (at && at !== document.body && !isInOpenLayer(at) && !at.closest(`[${COMPOSER_ATTRIBUTE}]`)) return;
    takeKeyboard();
  }, [takeKeyboard]);

  // Mode select panel: closes on outside click / Esc.
  useEffect(() => {
    if (!showModePanel) return;
    const onDocClick = (e: globalThis.MouseEvent) => {
      if (modePanelRef.current && !modePanelRef.current.contains(e.target as Node)) {
        setShowModePanel(false);
      }
    };
    const onEsc = (e: globalThis.KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        e.stopPropagation();
        setShowModePanel(false);
        returnKeyboard();
      }
    };
    document.addEventListener('mousedown', onDocClick);
    document.addEventListener('keydown', onEsc);
    return () => {
      document.removeEventListener('mousedown', onDocClick);
      document.removeEventListener('keydown', onEsc);
    };
  }, [showModePanel, returnKeyboard]);

  // Files dropped on the window from the operating system: the host receives them (the window has
  // dragDropEnabled) and pushes their paths as NATIVE_DROP_ENTRIES to the window that got the drop.
  useEffect(() => {
    return subscribe(MessageType.NATIVE_DROP_ENTRIES, (message) => {
      const entries = (message.payload?.entries as NativeDropEntry[] | undefined) ?? [];
      for (const entry of entries) {
        if (!entry.path) continue;
        if (entry.type === 'folder') {
          addFolderAttachment(entry.path, basename(entry.path));
        } else {
          addFileAttachment(entry.path, basename(entry.path));
        }
      }
    });
  }, [subscribe, addFileAttachment, addFolderAttachment]);

  // Catch HTML5 file drags anywhere in the window, not just the chat input box. Without
  // window-level dragover/drop preventDefault, the engine's default action navigates the
  // window to `file://...`.
  useEffect(() => {
    const isFileDrag = (e: DragEvent) =>
      !!e.dataTransfer && (
        e.dataTransfer.types.includes('Files') ||
        e.dataTransfer.types.includes('text/uri-list')
      );
    const handleWindowDragOver = (e: DragEvent) => {
      if (!isFileDrag(e)) return;
      e.preventDefault();
      // Always reflect drag state on the composer chrome, even when the user hovers
      // over the message list or another non-input region of the panel.
      setIsDragOver(true);
    };
    const handleWindowDragLeave = (e: DragEvent) => {
      // dragleave fires when leaving any child element too; relatedTarget=null is
      // the OS signal for the cursor actually leaving the window.
      if (!e.relatedTarget) setIsDragOver(false);
    };
    const handleWindowDrop = (e: DragEvent) => {
      if (!isFileDrag(e)) return;
      e.preventDefault();
      setIsDragOver(false);
      // Images are attached here; other files and folders arrive as NATIVE_DROP_ENTRIES (on
      // Windows after `handleDrop` hands them to the host, see `pageDrop.ts`).
      handleDrop(e as unknown as ReactDragEvent);
    };
    window.addEventListener('dragover', handleWindowDragOver);
    window.addEventListener('dragleave', handleWindowDragLeave);
    window.addEventListener('drop', handleWindowDrop);
    return () => {
      window.removeEventListener('dragover', handleWindowDragOver);
      window.removeEventListener('dragleave', handleWindowDragLeave);
      window.removeEventListener('drop', handleWindowDrop);
    };
  }, [handleDrop, setIsDragOver]);

  // On Linux and macOS the host owns file drops, so the highlight comes from its
  // drag events; the drop itself arrives as NATIVE_DROP_ENTRIES (above). On Windows
  // the page gets the HTML5 drag events above and the host sends none.
  useDesktopDropHighlight(setIsDragOver);

  // Hook up the command palette "Attach file..." item
  useEffect(() => {
    const handleAttachFromPalette = () => {
      if (harness === 'native') return;
      setShowAttachMenu(true);
    };
    window.addEventListener('command-palette:attach-files', handleAttachFromPalette);
    return () => window.removeEventListener('command-palette:attach-files', handleAttachFromPalette);
  }, [harness]);

  // Hook up the command palette "Schedule a message" item: opens the scheduled-send popover.
  // Anyone can open it; the sponsor gate applies when the popover is submitted.
  useEffect(() => {
    const handleOpenSchedule = () => setShowSchedulePopover(true);
    window.addEventListener(OPEN_SCHEDULE_SEND_EVENT, handleOpenSchedule);
    return () => window.removeEventListener(OPEN_SCHEDULE_SEND_EVENT, handleOpenSchedule);
  }, []);

  // Hook up the command palette "Resume conversation" item: clears the `/resume` text from the input.
  // (The session rail listens to the same event: it comes up with the keyboard in its search.)
  useEffect(() => {
    const handleResumeFromPalette = () => onChange('');
    window.addEventListener(OPEN_SESSION_DROPDOWN_EVENT, handleResumeFromPalette);
    return () => window.removeEventListener(OPEN_SESSION_DROPDOWN_EVENT, handleResumeFromPalette);
  }, [onChange]);

  // Hook up the command palette "Switch model..." item + the "/model [name]" slash command.
  // "/model sonnet" carries the name in detail.query so the overlay switches immediately.
  useEffect(() => {
    const handler = (e: Event) => {
      if (harness !== 'native' && !capabilities.modelSwitch) return;
      const query = (e as CustomEvent<{ query?: string }>).detail?.query;
      setModelSwitchQuery(typeof query === 'string' ? query : null);
      setShowModelSwitch(true);
    };
    window.addEventListener(SWITCH_MODEL_EVENT, handler);
    return () => window.removeEventListener(SWITCH_MODEL_EVENT, handler);
  }, [capabilities.modelSwitch, harness]);

  // Hook up the command palette "Effort" item: cycles the level on click
  useEffect(() => {
    const handler = () => { if (harness !== 'native') cycleEffort(); };
    window.addEventListener(EFFORT_CYCLE_EVENT, handler);
    return () => window.removeEventListener(EFFORT_CYCLE_EVENT, handler);
  }, [cycleEffort, harness]);

  // Hook up the command palette "Thinking" item: toggles on label click
  useEffect(() => {
    const handler = () => {
      if (harness === 'native') return;
      const current = claudeSettings.alwaysThinkingEnabled ?? true;
      void updateClaudeSetting('alwaysThinkingEnabled', !current);
    };
    window.addEventListener(THINKING_TOGGLE_EVENT, handler);
    return () => window.removeEventListener(THINKING_TOGGLE_EVENT, handler);
  }, [claudeSettings.alwaysThinkingEnabled, updateClaudeSetting, harness]);

  const disabled = isComposerLocked(sessionState, chatStream.error, workingDirectory);

  const modeConfig = INPUT_MODES[mode];
  // The loose modes keep their red edge; every other mode leaves the card neutral (board 2A).
  const dangerMode = mode === 'bypass' || mode === 'auto';

  // IME composition truth (ref-only) shared between this keydown handler and the
  // RichInput editor. Under JCEF the native `isComposing` flag is unreliable.
  const ime = useIMEComposition();

  const palette = useCommandPalette({
    onChange,
    textareaRef,
    // A command picked mid-input is completed into the text rather than run
    // (issue #244), so put the caret back after the inserted name — the user is
    // still writing the sentence it belongs to.
    onCompleteInline: (_value, caretOffset) => {
      requestAnimationFrame(() => {
        const el = textareaRef.current;
        if (el) setCaretOffset(el, caretOffset);
      });
    },
  });
  // Read through a ref inside onInsertMention: that callback outlives any single
  // render, and palette is recreated each one.
  const paletteRef = useRef(palette);
  paletteRef.current = palette;
  const palettePress = useOpenerPress(palette.showSlashCommands, palette.handleSlashButtonClick);

  // In a workspace, `@` searches every project of the chat; and where the backend knows
  // workspaces, it also offers files of known projects the chat does not have, which
  // choosing links to the chat first (board 2F).
  const workspaces = useWorkspacesOrNull();
  const chatWorkspace = workspaces?.chatWorkspace ?? null;
  const acrossProjects = chatWorkspace && chatWorkspace.projects.length > 1 ? chatWorkspace.projects : undefined;
  // Claude Code gets linked projects as `--add-dir` and the built-in agent as workspace roots; no ACP
  // harness takes extra roots, so a harness chat is not offered projects to link, and says why (the
  // footer of the menu, and the banner). Only a workspace that really has linked projects has anything to ignore.
  const hasLinkedProjects = !!chatWorkspace && chatWorkspace.projects.length > 1;
  const harnessUsesLinks = harness === 'claude' || harness === 'native';
  const harnessIgnoresLinks = !harnessUsesLinks && hasLinkedProjects && workspaces?.status === 'ready';
  const linkProjectToChat = workspaces?.status === 'ready' && harnessUsesLinks ? workspaces.linkProject : undefined;
  const reserveSessionId = chatStream.reserveSessionId;
  const onLinkProject = useCallback(
    async (project: WorkspaceProject, options: { saveAsWorkspace: boolean }): Promise<LinkOutcome> => {
      const sessionId = reserveSessionId?.() ?? null;
      if (!linkProjectToChat || !sessionId || !workingDirectory) return { ok: false, error: tw('mention.linkUnavailable') };
      const result = await linkProjectToChat(
        buildLinkProjectInput({
          sessionId,
          workingDirectory,
          ownProjects: chatWorkspace?.projects ?? [],
          project,
          saveAsWorkspace: options.saveAsWorkspace,
        }),
        { newChat: currentSessionId === null },
      );
      if (result.ok) return { ok: true };
      return { ok: false, error: result.unsupported ? tw('dialog.unsupported') : result.error };
    },
    [linkProjectToChat, reserveSessionId, workingDirectory, chatWorkspace, currentSessionId, tw],
  );

  const mention = useMention({
    workingDirectory,
    value,
    onChange,
    inputRef: textareaRef,
    projects: acrossProjects,
    onLinkProject: linkProjectToChat ? onLinkProject : undefined,
    // @-mention selection inserts an inline path token, then restores the caret just past the token.
    onInsertMention: (token, caretOffset, nextValue) => {
      setPathTokens(prev => (prev.includes(token) ? prev : [...prev, token]));
      // Picking a file settles the mention, so hand the shared slot back: a
      // "/command @file " line is a command again once the token is in
      // (issue #236). Without this the panel stays gone until the next keypress.
      paletteRef.current?.detectSlashCommand(nextValue, caretOffset);
      requestAnimationFrame(() => {
        const el = textareaRef.current;
        if (el) setCaretOffset(el, caretOffset);
      });
    },
  });

  // The @-mention list and the slash-command list close on Escape themselves
  // (in the editor's key handler); announce them so the question waiting in the
  // stream does not take the same key.
  useEscapeLayer(mention.isActive || palette.showSlashCommands);

  // Text handed over from outside the composer (context menu quote, palette
  // quick requests) goes after the draft, never over it.
  useEffect(() => {
    const handleInsert = (event: Event) => {
      const text = (event as CustomEvent<InsertIntoComposerDetail>).detail?.text;
      if (!text) return;
      // Deferred past the palette's clean-up, which clears a typed "/query"
      // after its item has run.
      setTimeout(() => {
        const next = appendToDraft(valueRef.current, text);
        onChange(next);
        resetHistory();
        setCollapsed(false);
        requestAnimationFrame(() => {
          const el = textareaRef.current;
          if (!el) return;
          el.focus();
          setCaretOffset(el, next.length);
        });
      }, 0);
    };
    window.addEventListener(INSERT_INTO_COMPOSER_EVENT, handleInsert);
    return () => window.removeEventListener(INSERT_INTO_COMPOSER_EVENT, handleInsert);
  }, [onChange, resetHistory, setCollapsed, textareaRef]);

  // A command picked from the palette completes the draft to `/<name> ` so its argument can be
  // typed. This replaces the draft (the palette clears the typed "/query" after its item ran), puts
  // the caret at the end, and re-runs the `/` detection so the next Enter still goes through the
  // command's expansion instead of sending the literal text to the model.
  const putDraft = useCallback((text: string, caret: number) => {
    setTimeout(() => {
      onChange(text);
      resetHistory();
      setCollapsed(false);
      requestAnimationFrame(() => {
        const el = textareaRef.current;
        if (!el) return;
        el.focus();
        setCaretOffset(el, caret);
        paletteRef.current?.detectSlashCommand(text, caret);
      });
    }, 0);
  }, [onChange, resetHistory, setCollapsed, textareaRef, paletteRef]);
  useEffect(() => {
    const handleSetDraft = (event: Event) => {
      const text = (event as CustomEvent<SetComposerDraftDetail>).detail?.text;
      if (typeof text !== 'string') return;
      putDraft(text, text.length);
    };
    window.addEventListener(SET_COMPOSER_DRAFT_EVENT, handleSetDraft);
    return () => window.removeEventListener(SET_COMPOSER_DRAFT_EVENT, handleSetDraft);
  }, [putDraft]);

  // A message stopped before it was answered comes back here: its text first, what was typed
  // since after it, and its attachments with the ones already on the composer.
  useEffect(() => {
    const handleRestore = (event: Event) => {
      const detail = (event as CustomEvent<RestoreToComposerDetail>).detail;
      if (!detail || detail.sessionId !== currentSessionId) return;
      if (detail.text) putDraft(putBeforeDraft(valueRef.current, detail.text), detail.text.length);
      const restored = detail.attachments
        .map(attachmentFromPayload)
        .filter((attachment): attachment is Attachment => attachment !== null)
        .filter(attachment => attachment.type !== AttachmentType.Image || (attachmentsEnabled && imagesEnabled))
        .filter(attachment => isTeamAttachment(attachment) || attachmentsEnabled);
      if (restored.length) restoreAttachments(restored);
    };
    window.addEventListener(RESTORE_TO_COMPOSER_EVENT, handleRestore);
    return () => window.removeEventListener(RESTORE_TO_COMPOSER_EVENT, handleRestore);
  }, [currentSessionId, putDraft, restoreAttachments, attachmentsEnabled, imagesEnabled]);

  // Text picked outside the chat (Try it on a skill: `/<name> `) waits for the composer of a new
  // built-in chat, like a picked team, and is put first in its draft with the caret after it, so
  // the next Enter goes through the command. Nothing is sent.
  useEffect(() => {
    if (currentSessionId !== null || loadedDraftKey !== newChatDraftKey) return;
    if (harness !== 'native' && !pendingComposerTextIsForAnyAgent()) return;
    const text = takePendingComposerText();
    if (text === null) return;
    putDraft(prependToDraft(valueRef.current, text), text.length);
  }, [harness, currentSessionId, loadedDraftKey, newChatDraftKey, pendingTeamTick, putDraft]);

  // The first message of a chat started elsewhere (a Jira issue on the Board) is sent as soon as
  // the new chat in its folder is ready, through the same send as a typed one, whichever agent runs
  // the chat. Pictures and files go only where this agent takes them; the message names every
  // copy's path anyway. A send that is refused leaves the text and the attachments in the composer.
  const { sendMessage } = chatStream;
  useEffect(() => {
    if (currentSessionId !== null || loadedDraftKey !== newChatDraftKey || !imagesKnown) return;
    const first = takePendingFirstMessage(workingDirectory);
    if (!first) return;
    const carried: Attachment[] = [
      ...(attachmentsEnabled && imagesEnabled ? first.images.map(image => new ImageAttachment(image)) : []),
      ...(attachmentsEnabled ? first.files.map(file => new FileAttachment(file)) : []),
    ];
    void sendMessage(first.text, mode, undefined, carried.length ? carried : undefined).then((accepted) => {
      if (accepted) return;
      putDraft(appendToDraft(valueRef.current, first.text), first.text.length);
      if (carried.length) restoreAttachments(carried);
    });
    // Sent once, when the new chat's draft is ready or a message arrives; the rest is read then.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [currentSessionId, loadedDraftKey, newChatDraftKey, workingDirectory, pendingTeamTick, imagesKnown]);

  // Hook up the command palette "Mention file..." item, and the Ctrl+P binding:
  // both put the caret in the composer behind an `@`.
  const openMentionPicker = useCallback(() => {
    // Defer to the next tick so that a closing palette gets out of the way before `@` is inserted.
    setTimeout(() => {
      const el = textareaRef.current;
      if (!el) return;

      // The palette opens from a button too, over a draft that must survive.
      const draft = valueRef.current;
      const next = draft && !/\s$/.test(draft) ? `${draft} @` : `${draft}@`;
      onChange(next);
      mention.detectMention(next, next.length);

      requestAnimationFrame(() => {
        el.focus();
        setCaretOffset(el, next.length);
      });
    }, 0);
  }, [onChange, mention, textareaRef]);

  useEffect(() => {
    window.addEventListener('command-palette:mention-file', openMentionPicker);
    return () => window.removeEventListener('command-palette:mention-file', openMentionPicker);
  }, [openMentionPicker]);

  // Ctrl/Cmd+P and Ctrl/Cmd+Shift+P ask the composer for one of its panels. The
  // request is read here when the composer mounts too: the key is pressed at the
  // window, sometimes on a page where this composer does not exist yet.
  useEffect(() => {
    const open = () => {
      const panel = takeComposerPanelRequest();
      if (!panel) return;
      setCollapsed(false);
      if (panel === 'slash') {
        // The service owns the panel's state; its button is the same entry point.
        paletteRef.current?.handleSlashButtonClick();
        textareaRef.current?.focus();
        return;
      }
      openMentionPicker();
    };
    open();
    window.addEventListener(OPEN_COMPOSER_PANEL_EVENT, open);
    return () => window.removeEventListener(OPEN_COMPOSER_PANEL_EVENT, open);
  }, [openMentionPicker, setCollapsed, textareaRef]);

  // Focus on session change or when input becomes enabled, but not out of something open above the
  // chat: a dialog, or the list of its scheduled messages, which can open together with it.
  useEffect(() => {
    if (!disabled) {
      const timer = setTimeout(() => {
        if (isInOpenLayer(document.activeElement)) return;
        textareaRef.current?.focus();
      }, 100);
      return () => clearTimeout(timer);
    }
  }, [currentSessionId, disabled, textareaRef]);

  // Focus textarea when window/document gains focus.
  // Only restore focus when nothing else is already focused (activeElement is
  // body). Switching between windows fires window 'focus' here repeatedly, and
  // unconditionally grabbing focus would let the composer keep stealing it back
  // from a field the user is typing in — a focus ping-pong. Guarding on
  // document.body keeps the "returning to the window restores the input" intent
  // without the tug-of-war.
  useEffect(() => {
    const handleFocus = () => {
      if (document.activeElement === document.body) {
        takeKeyboard();
      }
    };

    const handleVisibilityChange = () => {
      if (document.visibilityState === 'visible') {
        handleFocus();
      }
    };

    window.addEventListener('focus', handleFocus);
    document.addEventListener('visibilitychange', handleVisibilityChange);

    return () => {
      window.removeEventListener('focus', handleFocus);
      document.removeEventListener('visibilitychange', handleVisibilityChange);
    };
  }, [takeKeyboard]);

  // Reset ChatInput local state when the session changes
  const prevChatInputSessionRef = useRef(currentSessionId);
  useEffect(() => {
    const prev = prevChatInputSessionRef.current;
    prevChatInputSessionRef.current = currentSessionId;
    // Attachments go with the draft they belong to (`useDraftAttachments`).
    if (prev !== null && prev !== currentSessionId) {
      setPathTokens([]);
      // The prompt history resets itself on the session change — it owns its own
      // fetch for the new session, so nothing to clear here.
    }
  }, [currentSessionId]);

  const isActive = isBusy || isStreaming;

  // The message the core suggested after the last turn, greyed out in the empty box. Taking it
  // only fills the box: Enter still sends, as on the CLI.
  const improve = useImproveMessage({ ready: useAssistReady(harness === 'native') && !disabled, value, onChange });
  const { suggestion, dismiss: dismissSuggestion } = usePromptSuggestion({ sessionId: currentSessionId, busy: isActive, value });
  const acceptSuggestion = useCallback(() => {
    if (!suggestion) return;
    dismissSuggestion();
    onChange(suggestion);
    requestAnimationFrame(() => {
      const target = textareaRef.current;
      if (!target) return;
      target.focus();
      setCaretOffset(target, suggestion.length);
    });
  }, [suggestion, dismissSuggestion, onChange, textareaRef]);

  // Once a draft has settled, start Claude for this chat so the send does not
  // wait for the CLI to boot. A running turn already has its CLI.
  const hasDraft = value.trim().length > 0;
  const { prewarm } = chatStream;
  useEffect(() => {
    if (!hasDraft || isActive || disabled || harness === 'native') return;
    const timer = setTimeout(prewarm, PREWARM_AFTER_TYPING_MS);
    return () => clearTimeout(timer);
  }, [hasDraft, isActive, disabled, prewarm, currentSessionId, harness]);

  const isInterruptible = isActive;

  // Counts the Escapes that follow an interrupt (issue #330). A ref, not state:
  // it must survive re-renders without causing any, and the keydown effect reads
  // it directly.
  const escapeStreak = useRef(new EscapeStreak());
  const { cancelAllRunning, runningCount } = useBackgroundTaskActions();

  // Escape ×3 on an idle chat offers to stop the background tasks the interrupt
  // left running. Nothing running means nothing to ask about, so the gesture
  // stays silent rather than opening a dialog with no subject.
  const confirmStopBackgroundTasks = useCallback(async () => {
    if (runningCount === 0) return;
    const ok = await confirm({
      title: t('backgroundTasks.stopAll.title'),
      message: t('backgroundTasks.stopAll.message', { count: runningCount }),
      confirmLabel: t('backgroundTasks.stopAll.confirm'),
      variant: 'danger',
    });
    if (ok) cancelAllRunning();
  }, [runningCount, confirm, cancelAllRunning, t]);

  // ESC key: interrupt streaming or active state. Suppressed while the
  // schedule-send popover is open — there Escape closes the popover instead of
  // interrupting the stream (the popover owns its own Escape handler).
  //
  // Escape also carries a second gesture: three more presses on an already-idle
  // chat ask about stopping the background tasks the interrupt deliberately left
  // running (issue #330). EscapeStreak owns that rule; see its note on why a
  // four-tap run is interrupt + three.
  useEffect(() => {
    const handleEscKey = (e: globalThis.KeyboardEvent) => {
      // One still held from a list it closed does not go on to stop the reply.
      if (e.key !== 'Escape' || e.repeat || e.defaultPrevented) return;
      // The open surface owns Escape, regardless of listener registration order.
      if (showAttachMenu) {
        e.preventDefault();
        setShowAttachMenu(false);
        returnKeyboard();
        return;
      }
      // Also a question waiting in the stream: see escapeOwner.
      if (showSchedulePopover || showModePanel || showModelSwitch || escapeIsOwnedElsewhere()) return;

      if (isInterruptible) {
        e.preventDefault();
        escapeStreak.current.press(true);
        onStop();
        // Re-focus textarea after interrupt
        setTimeout(() => textareaRef.current?.focus(), 50);
        return;
      }

      // Idle chat. Only take over the key once the streak completes, so a lone
      // Escape still reaches whatever else listens for it.
      if (escapeStreak.current.press(false)) {
        e.preventDefault();
        void confirmStopBackgroundTasks();
      }
    };

    window.addEventListener('keydown', handleEscKey);
    return () => window.removeEventListener('keydown', handleEscKey);
  }, [isInterruptible, onStop, textareaRef, showAttachMenu, showSchedulePopover, showModePanel, showModelSwitch, confirmStopBackgroundTasks, returnKeyboard]);

  // The prompt history is no longer built from the loaded transcript. It cannot
  // be: pagination hands the webview the newest 50 *entries*, and entries are
  // dominated by tool_result plumbing, so a resumed session's typed prompts are
  // almost entirely outside what `messages` holds. useInputHistory asks the
  // backend, which has the whole active chain, instead.

  // Abandon history navigation once the composer is empty again, so the next Up
  // starts from the most recent prompt rather than resuming mid-walk.
  useEffect(() => {
    if (value === '') resetHistory();
  }, [value, resetHistory]);

  const handleRichChange = useCallback((newValue: string) => {
    onChange(newValue);
    // The caret decides which of the two dropdowns owns the slot above the
    // composer, so resolve it before either detector runs (issue #236).
    const caret = textareaRef.current ? getCaretOffset(textareaRef.current) : newValue.length;
    palette.detectSlashCommand(newValue, caret);
    mention.detectMention(newValue, caret);
  }, [onChange, palette, mention, textareaRef]);

  // Speech goes in where the caret was when listening began, and each later phrase after the one
  // before it, so the user may click elsewhere while speaking; a caret that is in the box when the
  // words arrive wins.
  const dictationCaretRef = useRef<number | null>(null);
  const insertDictated = useCallback((text: string) => {
    const el = textareaRef.current;
    const current = valueRef.current;
    const caret = el && document.activeElement === el
      ? getCaretOffset(el)
      : dictationCaretRef.current ?? current.length;
    const { value: next, caret: after } = spliceDictated(current, Math.min(caret, current.length), text);
    dictationCaretRef.current = after;
    onChange(next);
    setCollapsed(false);
    requestAnimationFrame(() => {
      const target = textareaRef.current;
      if (!target) return;
      target.focus();
      setCaretOffset(target, after);
    });
  }, [onChange, setCollapsed, textareaRef]);
  const dictation = useDictation(
    insertDictated,
    chatStream.nativeModelChoice?.profileId ?? chatStream.nativeModel?.profileId,
  );
  const toggleDictation = useCallback(() => {
    if (dictation.state !== 'listening') {
      const el = textareaRef.current;
      dictationCaretRef.current = el && document.activeElement === el ? getCaretOffset(el) : null;
      dictation.clearError();
    }
    dictation.toggle();
  }, [dictation, textareaRef]);
  const dictationError = dictation.error === 'denied'
    ? t('chatInput.dictation.denied')
    : dictation.error === 'no-microphone' ? t('chatInput.dictation.noMicrophone') : dictation.error;

  const submittingRef = useRef(false);
  const [isSubmitting, setIsSubmitting] = useState(false);

  useEffect(() => {
    markStartup('composer-mounted');
    if (!disabled && !isCollapsed) markStartup('composer-editable');
    // Excludes the need to type a draft, but includes the same submission locks
    // as the send control and a usable transport. This is not CLI/provider ready.
    if (!disabled && !isCollapsed && !isEffortSaving && !isSubmitting && bridge.isConnected) {
      markStartup('send-ready');
    }
  }, [disabled, isCollapsed, isEffortSaving, isSubmitting, bridge.isConnected]);
  const submitDraft = useCallback(async (delivery?: SendDelivery) => {
    if (submittingRef.current || disabled || isEffortSaving) return;
    if (!value.trim() && attachments.length === 0) return;
    submittingRef.current = true;
    setIsSubmitting(true);
    try {
      const accepted = await onSubmit(undefined, mode, attachments.length ? attachments : undefined, delivery);
      if (accepted === false) return;
      pushToHistory(value);
      // Remove only what this send accepted; preserve attachments added meanwhile.
      attachments.forEach(attachment => removeAttachment(attachment.id));
      setPathTokens(current => current.filter(token => !pathTokens.includes(token)));
    } finally {
      submittingRef.current = false;
      setIsSubmitting(false);
    }
  }, [disabled, isEffortSaving, value, attachments, mode, onSubmit, pushToHistory, removeAttachment, pathTokens]);

  const handleKeyDown = useCallback((e: KeyboardEvent<HTMLDivElement>) => {
    // Feed the IME truth: keyCode 229 means the IME is still processing this
    // keystroke, so mark composition active before any Enter decision runs.
    ime.noteKeyDown(e.nativeEvent.keyCode);

    // Alt+D starts and stops dictation (Ctrl+D and Cmd+D belong to the editor and the OS).
    if (e.altKey && !e.ctrlKey && !e.metaKey && !e.shiftKey && e.code === 'KeyD' && dictation.available) {
      e.preventDefault();
      toggleDictation();
      return;
    }

    // Shift+Tab: switch mode
    if (e.shiftKey && e.key === 'Tab') {
      e.preventDefault();
      cycleMode();
      return;
    }

    // A suggested next message: Tab or the right arrow puts it in the empty box, as on the CLI.
    // Without one, Tab moves the focus on as it always did.
    if (suggestion && (e.key === 'Tab' || e.key === 'ArrowRight')
      && !e.shiftKey && !e.ctrlKey && !e.altKey && !e.metaKey
      && !mention.isActive && !palette.showSlashCommands && !ime.isComposing()) {
      e.preventDefault();
      acceptSuggestion();
      return;
    }

    // Cmd+Arrow is not handled here. useCaretBoundaryKeys claims it at the
    // window in the capture phase, for every text field in the app at once —
    // including this one, and including the history navigation below, which
    // reads a bare ArrowUp and must not see a Cmd+ArrowUp meaning "go to the
    // top of the text".

    // Mention interaction (must precede slash command handling)
    if (mention.isActive && mention.handleKeyDown(e)) return;

    // Slash command interaction
    if (palette.handleSlashKeyDown(e, value)) return;

    // Enter: submit or newline depending on useCtrlEnterToSend setting.
    // IME composition and mobile guards always apply to the submit path.
    // Enter is double-detected (key OR keyCode 13) because non-English layouts
    // under JCEF can surface it with a non-"Enter" key string (issue #215).
    const isEnterKey = e.key === 'Enter' || e.nativeEvent.keyCode === 13;
    if (isEnterKey) {
      // Combine our composition truth with the native flag: either being set
      // means "in composition", since JCEF's native flag alone is unreliable.
      const isIMEComposing = ime.isComposing() || e.nativeEvent.isComposing;
      // Alt+Enter sends in either send-key mode: it is how a reply that is running is stopped
      // for this message. The plain send key does what the "while a reply is running" setting says.
      const altSend = isAltEnterSend({
        key: e.key,
        keyCode: e.nativeEvent.keyCode,
        altKey: e.altKey,
        shiftKey: e.shiftKey,
        ctrlKey: e.ctrlKey,
        metaKey: e.metaKey,
        isComposing: isIMEComposing,
        isMobile: isMobile(),
      });
      const willSubmit = altSend || shouldSubmitOnEnter(
        {
          key: e.key,
          keyCode: e.nativeEvent.keyCode,
          shiftKey: e.shiftKey,
          ctrlKey: e.ctrlKey,
          metaKey: e.metaKey,
          isComposing: isIMEComposing,
          isMobile: isMobile(),
        },
        appSettings.useCtrlEnterToSend ?? false,
      );
      if (willSubmit) {
        e.preventDefault();
        // One still held from the list it chose a row in sends nothing.
        if (!e.repeat && !disabled && !isEffortSaving && (value.trim() || attachments.length > 0)) {
          void submitDraft(deliveryFor({ altKey: e.altKey, active: isActive }, appSettings.enterWhileRunning));
        }
        return;
      }
      // Not a submit. Insert a newline explicitly (issue #215): under JCEF a
      // plain Enter in a non-English layout is otherwise swallowed as an IME
      // commit and no line break appears. While composing we do NOT touch it —
      // the composition confirmation owns that keystroke.
      if (!isIMEComposing) {
        e.preventDefault();
        insertNewlineAtCursor();
        const text = e.currentTarget.textContent ?? '';
        handleRichChange(text);
      }
      return;
    } else if (e.key === 'ArrowUp' && !palette.showSlashCommands) {
      // Moving comes first, and the history only gets the key once the caret has
      // nowhere left to go: Up walks up the visual rows, then from the top row to
      // the very first character, and only the press after that — one the
      // composer would not act on at all — recalls the previous prompt.
      //
      // This used to scan the text for "\n" instead, which is the mistake
      // utils/domSelection warns about: a soft-wrapped prompt is one run of text
      // with no newline in it, so every visual row read as "the first line" and
      // Up jumped to the previous prompt mid-paragraph.
      if (!arrowRecallsHistory(e, e.currentTarget, CaretDirection.Backward)) return;

      const historyValue = navigateUp(value);
      if (historyValue === null) return;
      e.preventDefault();
      onChange(historyValue);
      // Land on the character the walk continues from, so holding Up keeps
      // moving through prompts instead of re-crossing the one just recalled.
      requestAnimationFrame(() => {
        const target = textareaRef.current;
        if (target) setCaretOffset(target, 0);
      });
    } else if (e.key === 'ArrowDown' && !palette.showSlashCommands) {
      // The mirror of Up: the last character, not the last row.
      if (!arrowRecallsHistory(e, e.currentTarget, CaretDirection.Forward)) return;

      const historyValue = navigateDown();
      if (historyValue === null) return;
      e.preventDefault();
      onChange(historyValue);
      requestAnimationFrame(() => {
        const target = textareaRef.current;
        if (target) setCaretOffset(target, historyValue.length);
      });
    }
  }, [disabled, isEffortSaving, value, attachments.length, submitDraft, navigateUp, navigateDown, onChange, palette, mention, cycleMode, appSettings.useCtrlEnterToSend, appSettings.enterWhileRunning, isActive, ime, handleRichChange, textareaRef, dictation.available, toggleDictation, suggestion, acceptSuggestion]);

  // Wrap the attachment paste handler so images keep their dedicated path while
  // text goes through the browser's own editing pipeline.
  //
  // Text is deliberately NOT intercepted (issue #286). Cancelling the paste and
  // writing the result through onChange used to strip formatting and keep
  // `value` authoritative, but it also meant the browser never recorded the
  // edit, so Cmd/Ctrl+Z could not undo a paste while text typed afterwards
  // undid normally. The editor is `contentEditable="plaintext-only"`, which
  // already drops rich markup on paste, so letting the default run costs us
  // nothing on formatting and restores undo. The resulting `input` event feeds
  // handleRichChange, which keeps `value` in sync and runs both detectors.
  const attachLargePaste = useLargePaste(bridge.send, addFileAttachment);
  const handleRichPaste = useCallback((e: ReactClipboardEvent<HTMLDivElement>) => {
    if (clipboardCarriesImage(e.clipboardData)) {
      // Delegate image handling (it calls preventDefault internally).
      handlePaste(e);
      return;
    }

    // A very large paste becomes an attachment chip: the box would have to lay out
    // all of it, and the user could no longer see what they are writing around it.
    const pasted = e.clipboardData?.getData('text/plain') ?? '';
    if (attachmentsEnabled && isLargePaste(pasted)) {
      e.preventDefault();
      void attachLargePaste(pasted);
      return;
    }

    // Text falls through untouched: the default paste inserts it, records the
    // undo entry, and fires `input`, which handleRichChange picks up.
  }, [handlePaste, attachmentsEnabled, attachLargePaste]);

  const hasValue = !!value.trim() || attachments.length > 0;

  return (
    <div className="workbench-composer-wrap max-w-column mx-auto px-4" data-composer data-collapsed={isCollapsed}
      data-ledger-next={ledger ? t('ledger.next') : undefined} data-ledger-first={ledger ? t('ledger.first') : undefined}>
      {isCollapsed && <div className="workbench-composer-collapsed">
        <button type="button" className="flex flex-1 min-w-0 items-center gap-2 text-start"
          aria-expanded={false} aria-controls={composerId} onClick={focusComposer}>
          <PencilSquareIcon className="w-4 h-4 shrink-0" />
          <span>{labels.open}</span>
          {hasValue && <span className="text-text-tertiary text-xs truncate">{labels.draft}</span>}
          <ChevronUpIcon className="w-4 h-4 ms-auto shrink-0" />
        </button>
        {isActive && <button type="button" className="workbench-composer-control text-state-error-fg"
          title={stopLabel} aria-label={stopLabel} onClick={onStop}>
          <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><rect x="4" y="4" width="8" height="8" rx="1" /></svg>
        </button>}
      </div>}
      <div id={composerId} hidden={isCollapsed}>
      {/* Auto mode downgrade notice: auto was requested but the CLI doesn't support it here, so the default mode was applied */}
      {autoFallbackNotice && (
        <InputBanner
          message={t('chatInput.autoModeFallback')}
          onClose={dismissAutoFallback}
        />
      )}
      <ChatAgentMissingNotice />
      <ChatAgentNotice />
      <FileSuggestionTrustNotice />
      {/* A workspace window on a harness: the linked projects are not shared with the agent. */}
      {harnessIgnoresLinks && chatWorkspace && (
        <InputBanner message={tw('harness.linkedProjectsClaudeOnly')} />
      )}
      {/* Main input container — drag/drop is handled across the whole panel by a window-level listener. */}
      <div
        data-danger={dangerMode || undefined}
        // A turn is running: the composer's edge shows it (styles/atmosphere.css).
        data-active={isActive || undefined}
        className={`
          workbench-composer relative border bg-surface-raised
          transition-colors duration-150
          ${isDragOver
            ? 'border-border-focus bg-accent-primary/5'
            : isFocused
              ? (dangerMode ? `${modeConfig.borderColorFocused} outline outline-4 ${modeConfig.outline}` : 'border-border-focus outline outline-4 outline-accent-primary/15')
              : (dangerMode ? modeConfig.borderColor : 'border-border-default')}
        `}
      >
        {/* Mention dropdown. Shares this slot with the slash command panel;
            the panel yields whenever the caret is in an @token (issue #236),
            so the two never render at once. */}
        {mention.isActive && (
          // Above the changes bar (and the rest of the footer) it opens over, with a
          // little air over the composer's edge like the other popovers.
          <div data-mention-dropdown className="absolute bottom-full start-0 z-30 mb-2 w-full">
            <MentionDropdown
              results={mention.results}
              selectedIndex={mention.selectedIndex}
              isLoading={mention.isLoading}
              onHighlight={mention.highlightResult}
              onSelect={mention.selectResult}
              onClose={mention.close}
              groups={mention.groups}
              link={mention.link}
              note={harnessIgnoresLinks ? tw('harness.linkedProjectsClaudeOnly') : undefined}
            />
          </div>
        )}

        {/* Slash command panel. Yields the shared slot to an active mention so
            the two can never stack — matching the keydown order above, where
            mention handling also runs first. detectSlashCommand already closes
            the panel on caret-in-@token; this also covers the paths that open
            it without a caret (e.g. the "/" toolbar button). */}
        {palette.showSlashCommands && !mention.isActive && (
          <div data-slash-panel-slot>
            <CommandPalettePanel
              sections={palette.filteredSections}
              selectedSectionIndex={palette.selectedSectionIndex}
              selectedItemIndex={palette.selectedItemIndex}
              filterQuery={palette.filterQuery}
              onItemClick={palette.selectItem}
              onItemExecute={palette.handlePanelItemExecute}
              onClose={palette.closePanel}
            />
          </div>
        )}

        {/* Model switch panel. Its chip is in this card's bottom row now (it was in the
            header), so the list opens upward from the card, as the composer placement does. */}
        {showModelSwitch && (
          harness === 'native'
            ? <div className="absolute bottom-full start-0 w-full z-30 mb-2">
                <NativeModelPicker onClose={() => {
                  setShowModelSwitch(false);
                  setModelSwitchQuery(null);
                  // At once, not after the unmount: a press outside the list closes it too, and what was pressed keeps the keyboard then.
                  returnKeyboard();
                }} />
              </div>
            : <ModelSwitchOverlay
                placement="composer"
                autoSelectQuery={modelSwitchQuery}
                onClose={() => { setShowModelSwitch(false); setModelSwitchQuery(null); returnKeyboard(); }}
              />
        )}

        {/* Schedule-send popover (from the Context section). Floats above the
            composer; pre-filled from the current draft. Closing it returns focus
            to the composer (the popover took focus for its message box). */}
        {showSchedulePopover && (
          <div className="absolute bottom-full start-0 w-full z-30 mb-2">
            <ScheduleSendPopover
              onClose={() => {
                setShowSchedulePopover(false);
                // Defer past unmount so focus lands on the composer, not a
                // node being torn down (matches the mode-panel restore pattern).
                setTimeout(takeKeyboard, 0);
              }}
            />
          </div>
        )}

        {/* Drag-over overlay */}
        <DragOverlay visible={isDragOver} />

        {/* Minimize, on the box's own top edge like a tool window's hide
            button, so it cannot be mistaken for a menu in the toolbar below. */}
        <Tooltip content={labels.collapse} placement="top">
          <button type="button" className="workbench-composer-minimize" aria-label={labels.collapse}
            aria-expanded={true} aria-controls={composerId} onClick={() => {
              textareaRef.current?.blur();
              setShowAttachMenu(false);
              setShowModePanel(false);
              palette.closePanel();
              setCollapsed(true);
            }}><MinusIcon className="w-3.5 h-3.5" /></button>
        </Tooltip>

        {/* Composer area. The mic button overlaps the input's top-right corner,
            so this is the relative positioning anchor. */}
        <div className="relative py-1">
          <RichInput
            ref={textareaRef}
            ime={ime}
            value={value}
            onChange={handleRichChange}
            onKeyDown={handleKeyDown}
            onFocus={() => setIsFocused(true)}
            onBlur={() => setIsFocused(false)}
            onPaste={handleRichPaste}
            placeholder={suggestion ?? (acrossProjects
              ? tw(isActive ? 'composer.queuePlaceholder' : 'composer.placeholder', { agent })
              : isActive ? t('chatInput.placeholder.queueMessage') : t('suggestedCommands.placeholder', { agent }))}
            disabled={disabled}
            ariaLabel={t('chatInput.ariaLabel', { agent })}
            highlightTokens={pathTokens}
          />
        </div>
        {suggestion && (
          <p data-prompt-suggestion className="m-0 px-3 pb-1.5 text-xs text-text-tertiary">
            {/* The key works from the box; the button is for a pointer or a touch screen. */}
            <button type="button" className="inline-flex items-center gap-1.5 rounded hover:text-text-secondary focus-visible:outline focus-visible:outline-1"
              aria-label={t('chatInput.promptSuggestion.use', { text: suggestion })}
              onMouseDown={e => e.preventDefault()} onClick={acceptSuggestion}>
              <kbd aria-hidden="true" className="rounded border border-current px-[6px] py-px font-mono text-caption font-normal opacity-80">Tab</kbd>
              <span aria-hidden="true">{t('chatInput.promptSuggestion.hint')}</span>
            </button>
          </p>
        )}

        <ImproveMessageNote state={improve} onDone={returnKeyboard} />

        {/* Attachment preview. Automatic API recovery reports in the transcript, where the reply continues. */}
        <AttachmentPreview
          attachments={attachments}
          onRemove={removeAttachment}
        />
        {harness === 'native' && teamAttachment && <TeamHint team={teamAttachment} />}

        {/* Error message */}
        {dictationError && (
          <div role="alert" className="px-3 pb-1.5 text-xs text-state-error-fg">
            {dictationError}
          </div>
        )}
        {attachmentError && (
          <div className="px-3 pb-1.5 text-xs text-state-error-fg">
            {attachmentError}
          </div>
        )}

        {isEffortSaving && <p role="status" className="px-3 pb-1 text-xs text-text-tertiary">{t('common:effortControl.saving')}</p>}
        {effortError && <p role="alert" className="px-3 pb-1 text-xs text-state-error-fg">{effortError}</p>}

        {/* Bottom row (board 2A): two wrapping groups — who runs the chat, then
            how it behaves — and the actions that must stay whole. The groups wrap
            as units, so a long model or mode name moves to its own line instead of
            being clipped (issue #217, readability brief). */}
        <div className="workbench-composer-toolbar flex flex-wrap items-center gap-1">
          <div data-composer-group="identity" className="flex min-w-0 flex-wrap items-center gap-0.5 xs:gap-1">
            {/* The attach menu opens from this button, upward, so it anchors here. */}
            <div className="relative shrink-0">
              <AttachMenu
                addImageAttachment={addImageAttachment}
                addFileAttachment={addFileAttachment}
                addFolderAttachment={addFolderAttachment}
                imagesEnabled={imagesEnabled}
                foldersEnabled={harness !== 'native'}
                isOpen={showAttachMenu}
                onClose={() => { setShowAttachMenu(false); returnKeyboard(); }}
              />
              <button
                type="button"
                className="workbench-composer-control"
                disabled={!attachmentsEnabled}
                {...attachPress}
                title={!attachmentsEnabled ? t('native.attachmentsUnavailable') : t('chatInput.actionButtons.attachFile')}
                aria-label={t('chatInput.actionButtons.attachFile')}
                aria-haspopup="menu"
                aria-expanded={showAttachMenu}
              >
                <svg className="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                  <path d="m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48"/>
                </svg>
              </button>
            </div>
            <ModelTag open={showModelSwitch} />
            {harness === 'native' && <TeamPicker team={teamAttachment} onPick={addTeamAttachment} onClear={removeTeamAttachment} onClosed={toWaitingCard} />}
            {harness === 'native' && <PromptMenu turnActive={isActive} />}
          </div>

          <div data-composer-group="behavior" className="flex min-w-0 flex-wrap items-center gap-0.5 xs:gap-1">
            {harness !== 'native' && <EffortChip onDone={returnKeyboard} />}
            {/* Anchor to the composer so narrow desktop panels also constrain the menu. */}
            <div className="flex items-center min-w-0" ref={modePanelRef}>
              {showModePanel && (
                <div className="absolute bottom-full start-0 z-30 mb-2 w-[320px] max-w-full">
                  <ModeSelectPanel
                    modes={availableModes}
                    currentMode={mode}
                    onSelect={(m) => { setInputMode(m); setShowModePanel(false); returnKeyboard(); }}
                  />
                </div>
              )}
              <InputModeTag mode={mode} open={showModePanel} onClick={() => setShowModePanel((v) => !v)} />
            </div>
          </div>

          {/* The commands button and the send controls must always stay whole, so
              shrink-0 protects them (issue #217). */}
          <div className="ms-auto flex items-center gap-0.5 xs:gap-1 shrink-0">
            <ImproveMessageButton state={improve} onDone={returnKeyboard} />
            {/* The one way into commands and settings; typing "/" opens the same
                panel. */}
            <Tooltip content={labels.commandsHint} placement="top">
              <button type="button" className="workbench-composer-control" aria-label={labels.commands}
                aria-haspopup="menu" aria-expanded={palette.showSlashCommands} {...palettePress}>
                {/* The key that opens the panel, rather than a settings glyph. */}
                <span aria-hidden="true" className="flex h-4 w-4 shrink-0 items-center justify-center font-mono text-heading font-semibold leading-none">/</span>
              </button>
            </Tooltip>
            <ContextWindowTag />
            {dictation.available && (
              <DictationButton state={dictation.state} level={dictation.level}
                disabled={disabled} onToggle={toggleDictation} />
            )}
            <ActionButtons
              isActive={isActive}
              disabled={disabled || isEffortSaving || isSubmitting}
              hasValue={hasValue}
              onSubmit={() => { void submitDraft(); }}
              onStop={onStop}
              stopLabel={stopLabel}
            />
          </div>
        </div>
      </div>
      </div>
      {/* A question shown only once, on the first mic click. It sits at the top of the
          render tree because it is drawn through a Portal, so its position doesn't affect
          layout, and inside the input it would vanish when the composer conditionally unmounts. */}
      {confirmDialog}
    </div>
  );
});
