import { createContext, lazy, Suspense, useCallback, useContext, useMemo, useRef, useState, ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { useChatStreamContext } from '@/contexts/ChatStreamContext';
import { useChatInputState } from '@/contexts/ChatInputStateContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useCliConfig } from '@/contexts/CliConfigContext';
import { useBridge } from '@/hooks/useBridge';
import { useCurrentModel } from '@/hooks/useCurrentModel';
import { getModelEffortConfig } from '@/types/effort';
import { resolveModelInfo } from '@/types/models';
import { getAdapter } from '@/adapters';
import { Route, isSettingsRoute, pathToRoute } from '@/router';
import { CLOSE_SETTINGS_EVENT, openSettingsAt } from '@/utils/openSettingsAt';
import { useConfirmDialog } from '@/components/ConfirmDialog/useConfirmDialog';
import { SWITCH_MODEL_EVENT } from '@/pages/ChatPage/ModelSwitchOverlay';
import { shortcutMatches } from '@/shortcuts/registry';
import {
  NEW_CHAT_EVENT,
  TOGGLE_COMMAND_PALETTE_EVENT,
  TOGGLE_RAIL_EVENT,
  isNewChatShortcut,
  isNewWindowShortcut,
  isSearchShortcut,
  isToggleRailShortcut,
  type NewChatEventDetail,
} from '@/components/AppShell/railState';
import {
  REVIEW_SHEET_COMMANDS,
  dispatchReviewCommand,
  matchReviewShortcut,
} from '@/components/ReviewSheet/reviewShortcuts';
import { ROTATE_MODEL_EVENT } from '@/pages/ChatPage/ChatInput/ModelTag';
import {
  composerPanelShortcutFor,
  requestComposerPanel,
} from '@/pages/ChatPage/ChatInput/composerPanelRequest';
import { OPEN_SESSION_DROPDOWN_EVENT } from './sections/context/items';
import { PanelItemType, PanelSection } from '@/types/commandPalette';
import type { SlashCommandInfo } from '@/types/slashCommand';
import type { NativeCommandList } from '@/shared';
import { MessageType } from '@/shared';
import { CommandPaletteServices, type RunningWork } from './types';
import { runningWorkOf } from './clearConversation';
import { useNativeTasks } from '@/contexts/NativeTasksContext';
import { useOpenChatTasks } from '@/pages/ChatPage/taskBoard/useOpenChatTasks';
import { CommandPaletteRegistry } from './CommandPaletteRegistry';
import { KeyboardRegistry } from './KeyboardRegistry';
import { applyModelCapabilityFlags } from './applyModelCapabilityFlags';
import { enKeyword } from './enKeyword';
import { useTranslation } from '@/i18n';
import { useSettings } from '@/contexts/SettingsContext';
import { resolveChatHarness } from '@/hooks/useChatHarness';
import { engineCapabilitiesFor } from '@/shared';
import {
  ContextSection,
  QuickRequestsSection,
  ModelSection,
  CustomizeSection,
  CustomCommandsSection,
  SlashCommandsSection,
  SettingsSection,
  SupportSection,
  ClearCommand,
  buildControlRequestCommands,
  CliPassthroughCommand,
  ModelSlashCommand,
  getContextItems,
  getQuickRequestItems,
  getModelItems,
  getCustomizeItems,
  getCustomCommandItems,
  getSettingsItems,
  getSupportItems,
} from './sections';
import { GoalCommand } from './sections/customCommands/goal';

interface CommandPaletteRegistryContextValue {
  registry: CommandPaletteRegistry;
  keyboardRegistry: KeyboardRegistry;
  sections: PanelSection[];
  /** Re-read the user's own commands; the panel does this every time it opens. */
  reloadCommands: () => void;
}

const NativeCompactionDialog = lazy(() => import('@/components/ConversationTools/NativeCompactionDialog').then(module => ({ default: module.NativeCompactionDialog })));

const CommandPaletteRegistryContext = createContext<CommandPaletteRegistryContextValue | undefined>(undefined);

export function useCommandPaletteRegistry(): CommandPaletteRegistryContextValue {
  const context = useContext(CommandPaletteRegistryContext);
  if (!context) {
    throw new Error('useCommandPaletteRegistry must be used within a CommandPaletteProvider');
  }
  return context;
}

/**
 * The sections whose items are built in, not reported by the CLI. Their labels
 * are read from i18n when the items are built, so this runs again when the UI
 * language changes — the user's language arrives with the settings, after the
 * first render, and the items would otherwise stay in the default language.
 */
function registerBuiltInSections(registry: CommandPaletteRegistry): void {
  registry.registerSection(new ContextSection(), getContextItems());
  registry.registerSection(new QuickRequestsSection(), getQuickRequestItems());
  registry.registerSection(new ModelSection(), getModelItems());
  registry.registerSection(new CustomizeSection(), getCustomizeItems());
  registry.registerSection(new SettingsSection(), getSettingsItems());
  registry.registerSection(new SupportSection(), getSupportItems());
}

interface CommandPaletteProviderProps {
  children: ReactNode;
}

export function CommandPaletteProvider({ children }: CommandPaletteProviderProps) {
  const chatStream = useChatStreamContext();
  const chatInputState = useChatInputState();
  const session = useSessionContext();
  const { settings } = useSettings();
  const native = resolveChatHarness(session.currentSession, settings.harness, session.currentSessionHarness) === 'native';
  const { send, isConnected } = useBridge();
  // The user's own Markdown commands. Read only when the panel can show them, and re-read each
  // time it opens, so a file added on disk appears without a restart.
  const commandList = useQuery({
    queryKey: [MessageType.GET_NATIVE_COMMANDS],
    enabled: isConnected,
    queryFn: () => send<NativeCommandList>(MessageType.GET_NATIVE_COMMANDS),
    staleTime: 0,
  });
  const refetchCommands = commandList.refetch;
  const reloadCommands = useCallback(() => {
    if (isConnected) void refetchCommands();
  }, [isConnected, refetchCommands]);
  const { controlResponse } = useCliConfig();
  const capabilities = engineCapabilitiesFor(native ? 'native' : 'claude', controlResponse?.response.response.capabilities);
  const compactionAdvertised = controlResponse?.response.response.capabilities?.compaction === true;
  const [compactionOpen, setCompactionOpen] = useState(false);
  const { confirmDialog, confirm } = useConfirmDialog();
  const openChatTasks = useOpenChatTasks();
  const currentModel = useCurrentModel();

  // The Effort and fast-mode rows only make sense on models that support
  // them. Rather than hiding them on unsupported models (e.g. Haiku), we
  // keep them visible but disabled with a hover tooltip explaining why —
  // matching the pattern already used for other disabled rows in the panel.
  // See applyModelCapabilityFlags for where this is applied to the built
  // sections.
  const supportsEffort = getModelEffortConfig(controlResponse, currentModel).supportsEffort;
  const models = controlResponse?.response?.response?.models ?? [];
  const supportsFastMode = resolveModelInfo(models, currentModel)?.supportsFastMode ?? false;

  // What the chat is doing and which chat it is, as of the latest render. `runningWork` and
  // `pauseGoal` read it when they run, so a command that waited on a question (/clear)
  // sees the chat as it is then, not as it was when the command started.
  const nativeTasks = useNativeTasks();
  const live = useRef({ chatStream, nativeTasks, session });
  live.current = { chatStream, nativeTasks, session };
  const readRunningWork = useCallback((): RunningWork => {
    const { chatStream: chat, nativeTasks: tasks } = live.current;
    return runningWorkOf({ ...chat, messages: chat.getMessages() }, tasks?.isNative ? tasks.runningCount : 0);
  }, []);
  const pauseGoal = useCallback(() => {
    const { currentSessionId, workingDirectory } = live.current.session;
    if (!currentSessionId) return;
    void Promise.resolve(send(MessageType.UPDATE_NATIVE_GOAL, { workingDir: workingDirectory, sessionId: currentSessionId, status: 'paused' }))
      .catch((error: unknown) => console.error('[CommandPalette] Failed to pause the goal:', error));
  }, [send]);

  // Services ref - always points to current React state
  const servicesRef = useRef<CommandPaletteServices>({
    chatStream: {
      // A getter, so the palette reads the messages when a command runs instead of
      // subscribing this provider to every streamed frame.
      get messages() { return chatStream.getMessages(); },
      isStreaming: chatStream.isStreaming,
      input: chatInputState.input,
      setInput: chatInputState.setInput,
      sendMessage: chatStream.sendMessage,
      runControlRequestCommand: chatStream.runControlRequestCommand,
      stop: chatStream.stop,
      get runningWork() { return readRunningWork(); },
      pauseGoal,
      continue: chatStream.continue,
      clearMessages: chatStream.clearMessages,
      resetStreamState: chatStream.resetStreamState,
      resetForSessionSwitch: chatStream.resetForSessionSwitch,
    },
    session: {
      currentSessionId: session.currentSessionId,
      sessionState: session.sessionState,
      workingDirectory: session.workingDirectory,
      inputMode: session.inputMode,

      setSessionState: session.setSessionState,
      resetToNewSession: session.resetToNewSession,
    },
    adapter: {
      openNewTab: () => getAdapter().openNewTab(),
      openSettings: () => openSettingsAt(Route.SETTINGS_MODEL),
      openTerminal: (workingDir) => getAdapter().openTerminal(workingDir),
    },
    ui: {
      confirm,
    },
    workflowState: {
      openPanel: (toolUseId) => openChatTasks?.(toolUseId),
    },
  });

  // Update servicesRef on every render
  servicesRef.current = {
    chatStream: {
      // A getter, so the palette reads the messages when a command runs instead of
      // subscribing this provider to every streamed frame.
      get messages() { return chatStream.getMessages(); },
      isStreaming: chatStream.isStreaming,
      input: chatInputState.input,
      setInput: chatInputState.setInput,
      sendMessage: chatStream.sendMessage,
      runControlRequestCommand: chatStream.runControlRequestCommand,
      stop: chatStream.stop,
      get runningWork() { return readRunningWork(); },
      pauseGoal,
      continue: chatStream.continue,
      clearMessages: chatStream.clearMessages,
      resetStreamState: chatStream.resetStreamState,
      resetForSessionSwitch: chatStream.resetForSessionSwitch,
    },
    session: {
      currentSessionId: session.currentSessionId,
      sessionState: session.sessionState,
      workingDirectory: session.workingDirectory,
      inputMode: session.inputMode,

      setSessionState: session.setSessionState,
      resetToNewSession: session.resetToNewSession,
    },
    adapter: {
      openNewTab: () => getAdapter().openNewTab(),
      openSettings: () => openSettingsAt(Route.SETTINGS_MODEL),
      openTerminal: (workingDir) => getAdapter().openTerminal(workingDir),
    },
    ui: {
      confirm,
    },
    workflowState: {
      openPanel: (toolUseId) => openChatTasks?.(toolUseId),
    },
  };

  // Create registries once
  const { registry, keyboardRegistry } = useMemo(() => {
    const reg = new CommandPaletteRegistry(servicesRef);
    const keyboardReg = new KeyboardRegistry();

    // Register sections with their commands/items
    registerBuiltInSections(reg);
    reg.registerSection(new SlashCommandsSection(), [
      new ClearCommand(),
    ]);

    // Auto-register keyboard bindings from commands
    const bindings = reg.getKeyboardBindings();
    for (const binding of bindings) {
      keyboardReg.register({
        id: binding.id,
        match: binding.handler,
        execute: binding.execute,
      });
    }

    // Register non-command keyboard shortcuts
    // Ctrl/Cmd+N is "New chat", as on the rail's row. The rail answers the event
    // when it is on screen with a project open; a window with no rail (nothing
    // answers) opens a window of its own instead, as the key always did.
    keyboardReg.register({
      id: 'new-chat',
      match: isNewChatShortcut,
      execute: async () => {
        const detail: NewChatEventDetail = { handled: false };
        window.dispatchEvent(new CustomEvent<NewChatEventDetail>(NEW_CHAT_EVENT, { detail }));
        if (detail.handled) return;
        try {
          await servicesRef.current.adapter.openNewTab();
        } catch (error) {
          console.error('[CommandPalette] Failed to open new tab:', error);
        }
      },
    });

    // Straight to the adapter rather than through the top bar's button: inside
    // the app shell the bar has no such button (the rail has "new chat").
    keyboardReg.register({
      id: 'new-tab',
      match: isNewWindowShortcut,
      execute: async () => {
        try {
          await servicesRef.current.adapter.openNewTab();
        } catch (error) {
          console.error('[CommandPalette] Failed to open new tab:', error);
        }
      },
    });

    // The app shell's command palette. A dialog that is open owns the keyboard, and the
    // palette itself is one: the shell's listener closes it from there.
    keyboardReg.register({
      id: 'command-palette',
      match: (e: KeyboardEvent) => shortcutMatches('command-palette', e),
      execute: async () => {
        window.dispatchEvent(new CustomEvent(TOGGLE_COMMAND_PALETTE_EVENT));
      },
    });

    // The rail's chat search: the same request `/resume` makes.
    keyboardReg.register({
      id: 'search-sessions',
      match: isSearchShortcut,
      execute: async () => {
        window.dispatchEvent(new CustomEvent(OPEN_SESSION_DROPDOWN_EVENT));
      },
    });

    // Ctrl/Cmd+P and Ctrl/Cmd+Shift+P: into the composer, with the file picker
    // or the command panel. They first leave a non-chat page (settings), and
    // they never fire inside a dialog (see composerPanelShortcutFor).
    const composerPanelBinding = (panel: 'mention' | 'slash') => ({
      id: panel === 'mention' ? 'composer-mention-panel' : 'composer-command-panel',
      match: (e: KeyboardEvent) => composerPanelShortcutFor(e) === panel,
      execute: async () => {
        if (isSettingsRoute(pathToRoute(window.location.pathname))) {
          window.dispatchEvent(new CustomEvent(CLOSE_SETTINGS_EVENT));
        }
        requestComposerPanel(panel);
      },
    });
    keyboardReg.register(composerPanelBinding('mention'));
    keyboardReg.register(composerPanelBinding('slash'));

    // Show or hide the session rail. The palette item and this binding both
    // arrive at the shell as the same event.
    keyboardReg.register({
      id: 'toggle-sidebar',
      match: isToggleRailShortcut,
      execute: async () => {
        window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT));
      },
    });

    keyboardReg.register({
      id: 'open-settings',
      match: (e: KeyboardEvent) => shortcutMatches('open-settings', e),
      execute: async () => {
        // The same keys that open Settings leave them again: one binding to
        // switch between the chat and its settings.
        if (isSettingsRoute(pathToRoute(window.location.pathname))) {
          window.dispatchEvent(new CustomEvent(CLOSE_SETTINGS_EVENT));
          return;
        }
        await openSettingsAt(Route.SETTINGS_MODEL);
      },
    });

    keyboardReg.register({
      id: 'open-model-menu',
      match: (e: KeyboardEvent) => shortcutMatches('switch-model', e),
      execute: async () => {
        window.dispatchEvent(new CustomEvent(SWITCH_MODEL_EVENT));
      },
    });

    keyboardReg.register({
      id: 'rotate-model',
      match: (e: KeyboardEvent) => shortcutMatches('rotate-model', e),
      execute: async () => {
        window.dispatchEvent(new CustomEvent(ROTATE_MODEL_EVENT));
      },
    });

    // The review sheet's keys: accept, reject, next and previous file. Each
    // matches only while the sheet is open and outside a text field, and reaches
    // the sheet as one event, so the keys keep their ordinary meaning otherwise.
    for (const command of REVIEW_SHEET_COMMANDS) {
      keyboardReg.register({
        id: `review-sheet-${command}`,
        match: (e: KeyboardEvent) => matchReviewShortcut(e) === command,
        execute: async () => dispatchReviewCommand(command),
      });
    }

    return { registry: reg, keyboardRegistry: keyboardReg };
  }, []);

  // Slash commands from CLI config (control_response)
  const commands = useMemo((): SlashCommandInfo[] => {
    return controlResponse?.response?.response?.commands ?? [];
  }, [controlResponse]);

  const { t, i18n: i18nInstance } = useTranslation();
  const language = i18nInstance.language;
  const registeredLanguage = useRef(language);

  const sections = useMemo(() => {
    if (registeredLanguage.current !== language) {
      registeredLanguage.current = language;
      registerBuiltInSections(registry);
    }
    if (commands.length > 0) {
      // The CLI omits `/reload-plugins` and `/btw` from a stream-json session's
      // command list, so they never reach `commands` — list them ourselves and
      // run them over the control_request the CLI does accept (#270).
      const localCommands = [
        new ClearCommand(),
        ...buildControlRequestCommands(),
      ];
      const localLabels: Set<string> = new Set(localCommands.map(c => c.label));
      const seen = new Set<string>();
      const dynamicCommands = commands
        .filter(cmd => {
          const normalized = cmd.name.startsWith('/') ? cmd.name : `/${cmd.name}`;
          if (localLabels.has(normalized) || seen.has(normalized)) return false;
          seen.add(normalized);
          return true;
        })
        .map((cmd, i) => {
          const normalized = cmd.name.startsWith('/') ? cmd.name : `/${cmd.name}`;
          // "/model" can't run in stream-json mode, so intercept it and drive
          // our own model switch instead of passing it to the CLI.
          return normalized === '/model'
            ? new ModelSlashCommand(cmd, 100 + i)
            : new CliPassthroughCommand(cmd, 100 + i);
        });
      const sortedCommands = [...localCommands, ...dynamicCommands]
        .sort((a, b) => a.label.localeCompare(b.label));
      sortedCommands.forEach((cmd, i) => { (cmd as { order: number }).order = i; });
      registry.registerSection(new SlashCommandsSection(), sortedCommands);
    }
    // Commands and skills: registered on every change and empty when there are none, so switching the
    // runtime never leaves the previous chat's commands behind. The user's own run on the built-in
    // agent; skills can be started on every harness, and a command of the same name wins.
    const ownCommands = native ? commandList.data?.commands ?? [] : [];
    const skillCommands = (commandList.data?.skills ?? []).filter(command => !ownCommands.some(own => own.name === command.name));
    registry.registerSection(
      new CustomCommandsSection(),
      [...(native ? [new GoalCommand()] : []), ...getCustomCommandItems([...ownCommands, ...skillCommands])],
    );
    const built = registry.buildSections().map(section => native ? { ...section,
      items: [...section.items.filter(item => !['attach-file', 'manage-mcp', 'open-terminal', 'effort', 'thinking', 'toggle-fast-mode', 'toggle-auto-resume', ...(!capabilities.modelSwitch ? ['switch-model'] : [])].includes(item.id)
        && section.id !== 'slashCommands')
        // Skills do these jobs in a built-in chat, so the quick requests wait to be typed.
        .map(item => section.id === 'quickRequests' ? { ...item, searchOnly: true }
          : item.id === 'open-workflows' ? { ...item, label: t('chat:taskBoard.title'), keywords: [...(item.keywords ?? []), enKeyword('chat:taskBoard.title')] }
          : item),
      ...(section.id === 'context' ? [{ id: 'compact-native-context', type: PanelItemType.Action as const,
        label: t('chat:compaction.title'), keywords: [enKeyword('chat:compaction.title'), 'compact'],
        disabled: !capabilities.compaction || !compactionAdvertised || !session.currentSessionId,
        action: () => setCompactionOpen(true) }] : [])],
    } : section);
    return built.map((s) => applyModelCapabilityFlags(s, { supportsEffort, supportsFastMode }));
  }, [registry, commands, supportsEffort, supportsFastMode, language, native, capabilities.modelSwitch, capabilities.compaction, compactionAdvertised, session.currentSessionId, t, commandList.data]);

  const contextValue = useMemo<CommandPaletteRegistryContextValue>(
    () => ({ registry, keyboardRegistry, sections, reloadCommands }),
    [registry, keyboardRegistry, sections, reloadCommands],
  );

  return (
    <CommandPaletteRegistryContext.Provider value={contextValue}>
      {confirmDialog}
      {native && compactionOpen && <Suspense fallback={null}><NativeCompactionDialog onClose={() => setCompactionOpen(false)} /></Suspense>}
      {children}
    </CommandPaletteRegistryContext.Provider>
  );
}
