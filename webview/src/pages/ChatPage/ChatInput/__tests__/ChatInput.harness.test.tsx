/**
 * No ACP harness takes extra roots, so the linked projects of a workspace reach only Claude Code. A
 * chat on a harness is not offered projects to link from `@`, and the composer says, in one sentence,
 * that linked projects are used only with Claude Code: in the footer of the menu, and in a banner
 * above the composer when the window is a workspace's.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { useSyncExternalStore } from 'react';
import { act, cleanup, render, screen, fireEvent, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SettingsProvider } from '@/contexts/SettingsContext';
import { ChatInputStateProvider } from '@/contexts/ChatInputStateContext';
import { ChatInputFocusProvider } from '@/contexts/ChatInputFocusContext';
import { resetIdentityStores } from '@/components/Identity';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { MessageType, type HarnessId } from '@/shared';
import { SessionState } from '@/types';
import { buildProjects } from '@/workspaces/projectTags';
import { ChatInput } from '../index';
import { LARGE_PASTE_CHARACTERS } from '../hooks/useLargePaste';
import { resetDraftAttachmentsForTests } from '../draftAttachments';
import {
  clearPendingComposerText,
  clearPendingFirstMessage,
  clearPendingTeam,
  prependToDraft,
  setPendingComposerText,
  setPendingFirstMessage,
  setPendingTeam,
  takePendingComposerText,
  takePendingFirstMessage,
  takePendingTeam,
} from '../composerEvents';

const SENTENCE = "Linked projects are used only with Claude Code and the built-in agent; this chat's agent works in the main project alone.";
const IMAGES_OFF = 'Image input is off for this provider. Turn on "The model accepts images" in Settings.';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), subscribe: vi.fn(() => () => {}), inputRef: { current: '' }, sendMessage: vi.fn(),
  noop: vi.fn(), submit: vi.fn(async () => true), mentionParams: [] as Array<Record<string, unknown>>, mentionActive: false,
  workspaces: null as null | Record<string, unknown>,
  provider: null as null | Record<string, unknown>,
  nativeModel: null as null | { profileId: string; imageInput: boolean },
  nativeModelChoice: null as null | { profileId: string; model: string },
  /** The chat the composer is on: an id, or null for a new chat. Moving it re-renders the composer, as a route change does. */
  session: { id: 'session' as string | null, listeners: new Set<() => void>() },
}));
const moveToChat = (id: string | null) => act(() => {
  mocks.session.id = id;
  mocks.session.listeners.forEach(listener => listener());
});
/** The active profile `on` has images as asked; `off` never does. */
const provider = (imageInput: boolean) => ({
  activeProfileId: 'on',
  profiles: [{ id: 'on', imageInput }, { id: 'off', imageInput: false }],
});
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: true }) }));
// The list of teams the window shares asks the bridge itself.
vi.mock('@/api/bridge/Bridge', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/Bridge')>()),
  getBridge: () => ({ isConnected: true, request: mocks.send, subscribe: mocks.subscribe, onConnectionChange: () => () => {} }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/work/ai-bridge' }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({
  workingDirectory: '/work/ai-bridge',
  currentSessionId: useSyncExternalStore(
    (listener) => { mocks.session.listeners.add(listener); return () => { mocks.session.listeners.delete(listener); }; },
    () => mocks.session.id,
  ),
  sessionState: SessionState.Idle,
  inputMode: 'ask_before_edit', availableModes: ['ask_before_edit'], cycleInputMode: mocks.noop, setInputMode: mocks.noop,
}) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({
  handleSubmit: mocks.submit, sendMessage: mocks.sendMessage, isStreaming: false, isBusy: false, stop: mocks.noop, error: null, prewarm: mocks.noop,
  reserveSessionId: () => 'reserved', nativeModel: mocks.nativeModel, nativeModelChoice: mocks.nativeModelChoice,
}) }));
vi.mock('@/contexts/WorkspacesContext', () => ({ useWorkspacesOrNull: () => mocks.workspaces }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({
  settings: {}, overrides: [], updateSetting: mocks.noop, updateSettingWithScope: mocks.noop, refreshSettings: mocks.noop,
}) }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => 'opus' }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { models: [] } } } }) }));
vi.mock('@/commandPalette/hooks/useCommandPalette', () => ({ useCommandPalette: () => ({
  sections: [], showSlashCommands: false, handleSlashKeyDown: () => false, detectSlashCommand: mocks.noop,
  handleSlashButtonClick: mocks.noop, closePanel: mocks.noop,
}) }));
vi.mock('../hooks/useMention', () => ({
  useMention: (params: Record<string, unknown>) => {
    mocks.mentionParams.push(params);
    return {
      isActive: mocks.mentionActive, results: [], selectedIndex: 0, isLoading: false, groups: [], link: null,
      detectMention: mocks.noop, handleKeyDown: () => false, selectResult: mocks.noop, close: mocks.noop,
    };
  },
}));
vi.mock('../hooks/useInputHistory', () => ({ useInputHistory: () => ({ pushToHistory: mocks.noop, navigateUp: mocks.noop, navigateDown: mocks.noop, resetHistory: mocks.noop }) }));
vi.mock('@/hooks/useEditorContext', () => ({ useEditorContext: () => {} }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({ useBackgroundTaskActions: () => ({ runningCount: 0, cancelAllRunning: mocks.noop }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({ useConfirmDialog: () => ({ confirmDialog: null, confirm: mocks.noop }) }));
vi.mock('../ContextWindowTag', () => ({ ContextWindowTag: () => null }));
vi.mock('../ChatAgentMissingNotice', () => ({ ChatAgentMissingNotice: () => null }));
vi.mock('../IdeSelectionTag', () => ({ IdeSelectionTag: () => null }));
vi.mock('../ModelTag', () => ({ ModelTag: () => null }));
vi.mock('@/pages/ChatPage/ModelSwitchOverlay', () => ({
  ModelSwitchOverlay: ({ onClose }: { onClose: () => void }) => <button type="button" autoFocus onClick={onClose}>Opus</button>,
  SWITCH_MODEL_EVENT: 'switch-model',
}));

const projects = buildProjects(['/work/ai-bridge', '/work/site']);
const workspace = { id: 'w1', name: 'AI Bridge and site', mainProject: '/work/ai-bridge', linkedProjects: ['/work/site'] };
function workspaces(status: string, inWorkspace: boolean) {
  return {
    status,
    chatWorkspace: inWorkspace ? { workspace, projects } : null,
    windowWorkspace: inWorkspace ? { workspace, projects } : null,
    linkProject: vi.fn(),
  };
}

function mount(harness: HarnessId) {
  render(
    <QueryClientProvider client={createTestQueryClient()}><SettingsProvider>
      <ChatHarnessContext.Provider value={harness}>
        <ChatInputStateProvider inputRef={mocks.inputRef}><ChatInputFocusProvider>
          <ChatInput />
        </ChatInputFocusProvider></ChatInputStateProvider>
      </ChatHarnessContext.Provider>
    </SettingsProvider></QueryClientProvider>,
  );
}

const lastMention = () => mocks.mentionParams[mocks.mentionParams.length - 1];

beforeEach(() => {
  vi.clearAllMocks();
  resetIdentityStores();
  mocks.session.id = 'session';
  mocks.mentionParams.length = 0;
  mocks.mentionActive = false;
  mocks.workspaces = null;
  mocks.provider = null;
  mocks.nativeModel = null;
  mocks.nativeModelChoice = null;
  mocks.send.mockImplementation(async (type: string) =>
    type === MessageType.GET_NATIVE_PROVIDER && mocks.provider ? mocks.provider : { status: 'ok' });
});

describe('pasting into the composer', () => {
  const paste = (text: string) => {
    const composer = screen.getByRole('textbox');
    return fireEvent.paste(composer, { clipboardData: { getData: () => text, items: [], types: ['text/plain'] } });
  };

  it('turns a very large paste into a chip and keeps it out of the box', async () => {
    mocks.send.mockImplementation(async (type: string) => (type === MessageType.SAVE_PASTED_TEXT
      ? { status: 'ok', path: '/data/pastes/pasted-text-1.txt', fileName: 'pasted-text-1.txt' }
      : { status: 'ok' }));
    mount('native');
    const large = 'x'.repeat(LARGE_PASTE_CHARACTERS);
    // false: the default paste, which would fill the box, was prevented.
    expect(paste(large)).toBe(false);
    expect(await screen.findByText('pasted-text-1.txt')).toBeInTheDocument();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.SAVE_PASTED_TEXT, { text: large });
  });

  it('leaves an ordinary paste to the box, undo and all', () => {
    mount('native');
    expect(paste('a short line')).toBe(true);
    expect(mocks.send).not.toHaveBeenCalledWith(MessageType.SAVE_PASTED_TEXT, expect.anything());
  });
});

/** The box takes the keyboard itself a moment after it is drawn; what comes after that is the list's doing. */
const mountAndSettle = async () => {
  mount('native');
  await waitFor(() => expect(screen.getByRole('textbox')).toHaveFocus());
};
const aMomentLater = () => act(async () => { await new Promise(resolve => setTimeout(resolve, 0)); });
/** A card that waits for an answer, with the control that takes its keyboard. */
const waitingCard = () => {
  const card = document.body.appendChild(document.createElement('div'));
  card.innerHTML = '<button data-card-focus>Allow once</button>';
  return { answer: card.querySelector('button')!, gone: () => card.remove() };
};
const messageBegun = async () => {
  mocks.session.id = null;
  setPendingComposerText('a message begun');
  mount('native');
  await waitFor(() => expect(screen.getByRole('textbox')).toHaveTextContent('a message begun'));
  return screen.getByRole('textbox');
};

describe('the list of permission modes over the composer', () => {
  const chip = () => screen.getByRole('button', { name: 'Ask before edits' });
  const modes = () => screen.queryByRole('group', { name: 'Modes' });
  const opened = () => {
    mount('native');
    expect(chip()).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(chip());
    expect(modes()!.contains(document.activeElement)).toBe(true);
    return document.activeElement!;
  };

  it('takes the keyboard as it opens and gives it to the text box when a mode is chosen', () => {
    fireEvent.click(opened());
    expect(modes()).toBeNull();
    expect(screen.getByRole('textbox')).toHaveFocus();
  });

  it('gives it back on Escape too', () => {
    fireEvent.keyDown(opened(), { key: 'Escape' });
    expect(modes()).toBeNull();
    expect(screen.getByRole('textbox')).toHaveFocus();
  });

  it('leaves it with what was pressed outside the list', async () => {
    await mountAndSettle();
    fireEvent.click(chip());
    expect(modes()!.contains(document.activeElement)).toBe(true);
    const attach = screen.getByRole('button', { name: 'Attach file' });
    fireEvent.mouseDown(attach);
    attach.focus();
    expect(modes()).toBeNull();
    // Nor is it taken back a moment later.
    await aMomentLater();
    expect(attach).toHaveFocus();
  });

  it('gives it to a card that waits while nothing is written in the box', async () => {
    const { answer, gone } = waitingCard();
    try {
      fireEvent.click(opened());
      expect(modes()).toBeNull();
      // From the text box the card's number keys and Enter would not reach it.
      expect(answer).toHaveFocus();
      // Nor would they once the user comes back to a window where nothing had the focus.
      act(() => answer.blur());
      fireEvent.focus(window);
      expect(answer).toHaveFocus();
      cleanup();

      // A message begun goes on where it was.
      const box = await messageBegun();
      fireEvent.click(chip());
      expect(modes()!.contains(document.activeElement)).toBe(true);
      fireEvent.click(document.activeElement!);
      expect(box).toHaveFocus();
    } finally {
      gone();
    }
  });

  it('sends nothing for the Enter that is still held from choosing a mode', async () => {
    const box = await messageBegun();
    fireEvent.click(chip());
    fireEvent.click(document.activeElement!);
    fireEvent.keyDown(box, { key: 'Enter', repeat: true });
    await aMomentLater();
    expect(mocks.submit).not.toHaveBeenCalled();
    expect(box).toHaveTextContent('a message begun');
    fireEvent.keyDown(box, { key: 'Enter' });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledTimes(1));
  });

  it('brings up no on-screen keyboard on a touch screen', () => {
    vi.stubGlobal('matchMedia', (query: string) => ({ matches: query === '(hover: none)', addEventListener: vi.fn(), removeEventListener: vi.fn() }));
    try {
      fireEvent.click(opened());
      expect(screen.getByRole('textbox')).not.toHaveFocus();
    } finally {
      vi.unstubAllGlobals();
    }
  });
});

describe("the built-in agent's list of models over the composer", () => {
  const list = () => screen.queryByRole('dialog', { name: 'Model and reasoning effort' });
  const opened = async () => {
    mocks.provider = { activeProfileId: 'on', profiles: [{ id: 'on', name: 'Gateway', model: 'model-a', endpoint: 'https://gateway.example.com', hasApiKey: true, protocol: 'openai_chat_completions' }] };
    mocks.send.mockImplementation(async (type: string) => (type === MessageType.GET_NATIVE_PROVIDER ? mocks.provider
      : type === MessageType.GET_NATIVE_MODELS ? { models: ['model-a'] } : { status: 'ok' }));
    await mountAndSettle();
    act(() => { window.dispatchEvent(new Event('switch-model')); });
    await waitFor(() => expect(list()?.contains(document.activeElement)).toBe(true));
  };

  it('gives the keyboard to the text box on Escape', async () => {
    await opened();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(list()).toBeNull();
    expect(screen.getByRole('textbox')).toHaveFocus();
  });

  it('leaves it with the button pressed outside the list', async () => {
    await opened();
    const attach = screen.getByRole('button', { name: 'Attach file' });
    fireEvent.mouseDown(attach);
    attach.focus();
    expect(list()).toBeNull();
    await aMomentLater();
    expect(attach).toHaveFocus();
  });

  // xterm focuses itself in its own mousedown and prevents the default, so the browser moves nothing afterwards.
  it('leaves it with a terminal, which takes it at the very press that closes the list', async () => {
    await opened();
    const terminal = document.body.appendChild(document.createElement('textarea'));
    terminal.addEventListener('mousedown', event => { event.preventDefault(); terminal.focus(); });
    try {
      fireEvent.mouseDown(terminal);
      expect(list()).toBeNull();
      expect(terminal).toHaveFocus();
    } finally {
      terminal.remove();
    }
  });
});

describe('the other lists over the composer', () => {
  it('have the keyboard while they are open, and hand it on as they close', async () => {
    mocks.provider = provider(true);
    await mountAndSettle();
    fireEvent.click(screen.getByRole('button', { name: 'Attach file' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Image' })).toBeEnabled());
    fireEvent.keyDown(document.activeElement!, { key: 'End' });
    expect(screen.getByRole('button', { name: 'File' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
    expect(screen.getByRole('button', { name: 'Image' })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
    expect(screen.queryByRole('button', { name: 'Image' })).toBeNull();
    expect(screen.getByRole('textbox')).toHaveFocus();
  });

  it('leave the keyboard to a card that came meanwhile, the attach menu and the models of Claude Code alike', async () => {
    mount('claude');
    await waitFor(() => expect(screen.getByRole('textbox')).toHaveFocus());
    const { answer, gone } = waitingCard();
    try {
      fireEvent.click(screen.getByRole('button', { name: 'Attach file' }));
      expect(answer).not.toHaveFocus();
      fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
      expect(answer).toHaveFocus();

      act(() => { window.dispatchEvent(new Event('switch-model')); });
      expect(screen.getByRole('button', { name: 'Opus' })).toHaveFocus();
      fireEvent.click(document.activeElement!);
      expect(screen.queryByRole('button', { name: 'Opus' })).toBeNull();
      expect(answer).toHaveFocus();
    } finally {
      gone();
    }
  });
});

describe('a chat on a harness, in a workspace window', () => {
  it('keeps text attachments available for the built-in agent while images follow the model', async () => {
    mocks.provider = provider(false);
    mount('native');
    // Text files work without image input, so the paperclip is enabled; only the image entry is
    // disabled, with the explanation that used to be the paperclip's.
    const attach = screen.getByRole('button', { name: 'Attach file' });
    expect(attach).toBeEnabled();
    expect(attach).toHaveAttribute('title', 'Attach file');
    fireEvent.click(attach);
    const image = screen.getByRole('button', { name: 'Image' });
    await waitFor(() => expect(image).toBeDisabled());
    expect(image).toHaveAttribute('title', IMAGES_OFF);
    // The explanation is visible in the menu, not only a title on a disabled control.
    expect(screen.getByText(IMAGES_OFF)).toBeVisible();
    // A folder attachment can only be refused by the built-in agent, so it is not offered at all.
    expect(screen.queryByRole('button', { name: 'Folder' })).toBeNull();
    expect(screen.getByRole('button', { name: 'File' })).toBeVisible();
  });
  it('offers images in a new chat, before any session has reported its model', async () => {
    mocks.provider = provider(true);
    mount('native');
    await waitFor(() => expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_PROVIDER));
    fireEvent.click(screen.getByRole('button', { name: 'Attach file' }));
    expect(screen.getByRole('button', { name: 'Image' })).toBeEnabled();
    expect(screen.queryByText(IMAGES_OFF)).toBeNull();
  });
  it('follows the profile picked before the first send', async () => {
    mocks.provider = provider(true);
    mocks.nativeModelChoice = { profileId: 'off', model: 'text-only' };
    mount('native');
    fireEvent.click(screen.getByRole('button', { name: 'Attach file' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Image' })).toBeDisabled());
  });
  it('follows a save in Settings over the model the chat loaded with', async () => {
    mocks.provider = provider(true);
    mocks.nativeModel = { profileId: 'on', imageInput: false };
    mount('native');
    await waitFor(() => expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_PROVIDER));
    fireEvent.click(screen.getByRole('button', { name: 'Attach file' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Image' })).toBeEnabled());
  });
  it('says above the composer that linked projects are used only with Claude Code', () => {
    mocks.workspaces = workspaces('ready', true);
    mount('opencode');
    expect(screen.getByText(SENTENCE)).toBeInTheDocument();
  });

  it('offers no project to link from @', () => {
    mocks.workspaces = workspaces('ready', true);
    mount('opencode');
    expect(lastMention().onLinkProject).toBeUndefined();
  });
});

describe('a chat on Claude Code, in the same window', () => {
  it('has no banner, and @ offers projects to link', () => {
    mocks.workspaces = workspaces('ready', true);
    mount('claude');
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(lastMention().onLinkProject).toBeTypeOf('function');
  });

  it('still offers the folder attachment, which a CLI runtime carries as a path line', () => {
    mount('claude');
    fireEvent.click(screen.getByRole('button', { name: 'Attach file' }));
    expect(screen.getByRole('button', { name: 'Folder' })).toBeVisible();
  });
});

describe('a chat on a harness, in a project window', () => {
  beforeEach(() => {
    mocks.workspaces = workspaces('ready', false);
  });

  it('has no banner, because there are no linked projects to speak of', () => {
    mount('opencode');
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
  });

  it('says nothing in the @ menu when this project window has no linked projects', () => {
    mocks.mentionActive = true;
    mount('opencode');
    // There is nothing to ignore, so the note would be noise (readability brief).
    expect(document.querySelector('[data-mention-note]')).toBeNull();
    expect(lastMention().onLinkProject).toBeUndefined();
  });

  it('says it in the footer of the @ menu when the workspace really has linked projects', () => {
    mocks.workspaces = workspaces('ready', true);
    mocks.mentionActive = true;
    mount('opencode');
    expect(document.querySelector('[data-mention-note]')).toHaveTextContent(SENTENCE);
    expect(lastMention().onLinkProject).toBeUndefined();
  });

  it('shows no such footer for Claude Code', () => {
    mocks.mentionActive = true;
    mount('claude');
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });
});

describe('where the backend knows no workspaces', () => {
  it('a harness chat is exactly as it was: no banner, no footer', () => {
    mocks.workspaces = workspaces('unavailable', false);
    mocks.mentionActive = true;
    mount('opencode');
    expect(screen.queryByText(SENTENCE)).not.toBeInTheDocument();
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });

  it('...and without a workspaces provider at all', () => {
    mocks.mentionActive = true;
    mount('opencode');
    expect(document.querySelector('[data-mention-note]')).toBeNull();
  });
});

describe('the team of a message', () => {
  const GIS = { id: 't1', name: 'GIS review', description: '', agents: ['postgis'], createdAt: null, updatedAt: null, plan: { goal: 'g', steps: [{ id: 'a', title: 'Index', prompt: 'p', context: '', scope: [], read_only: false, depends_on: [], base: 'source', locked: false }] } };
  const answerTeams = (template: Record<string, unknown> = GIS) => mocks.send.mockImplementation(async (type: string) =>
    type === MessageType.GET_NATIVE_TEAM_TEMPLATES ? { templates: [template] } : { status: 'ok' });

  const PICKED = 'Team: GIS review. Change or remove.';
  // A pick waits for the composer of a new chat; a chat that exists is not one.
  beforeEach(() => { clearPendingTeam(); resetDraftAttachmentsForTests(); mocks.session.id = null; });

  it('has a picker in a built-in chat and none in a chat on another agent', async () => {
    answerTeams();
    mount('native');
    expect(await screen.findByRole('button', { name: 'Choose a team' })).toBeInTheDocument();
    cleanup();
    mount('claude');
    await act(async () => {});
    expect(screen.queryByRole('button', { name: 'Choose a team' })).toBeNull();
  });

  it('has neither the picker nor the MCP prompts where there is no team and no prompt', async () => {
    mount('native');
    await act(async () => {});
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TEAM_TEMPLATES, {});
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MCP_PROMPTS, {});
    expect(screen.queryByRole('button', { name: 'Choose a team' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'MCP prompts' })).toBeNull();
  });

  it('takes the team a page picked before the chat mounted, once, and says what it will do', async () => {
    answerTeams();
    setPendingTeam({ id: 't1', name: 'GIS review' });
    mount('native');
    expect(await screen.findByRole('button', { name: PICKED })).toBeInTheDocument();
    expect(await screen.findByText("The lead agent will propose a plan from GIS review's steps for you to approve.")).toBeInTheDocument();
    expect(takePendingTeam()).toBeNull();
    cleanup();
    mount('native');
    expect(await screen.findByRole('button', { name: 'Choose a team' })).toBeInTheDocument();
  });

  it('takes a pick made from inside a chat once the same composer is on a new chat, and not before', async () => {
    answerTeams();
    mocks.session.id = 'session';
    mount('native');
    await act(async () => {});
    // The palette stores the pick, then resets the chat; the composer is not remounted.
    setPendingTeam({ id: 't1', name: 'GIS review' });
    await act(async () => {});
    expect(screen.getByRole('button', { name: 'Choose a team' })).toBeInTheDocument();
    moveToChat(null);
    expect(await screen.findByRole('button', { name: PICKED })).toBeInTheDocument();
    expect(takePendingTeam()).toBeNull();
  });

  it('never puts a pick on a chat that already exists', async () => {
    answerTeams();
    mocks.session.id = 'session';
    setPendingTeam({ id: 't1', name: 'GIS review' });
    mount('native');
    moveToChat('another');
    await act(async () => {});
    expect(screen.getByRole('button', { name: 'Choose a team' })).toBeInTheDocument();
    expect(takePendingTeam()).toEqual({ id: 't1', name: 'GIS review' });
  });

  it('takes a pick made while the new chat composer is already on screen', async () => {
    answerTeams();
    mount('native');
    await act(async () => {});
    expect(screen.getByRole('button', { name: 'Choose a team' })).toBeInTheDocument();
    setPendingTeam({ id: 't1', name: 'GIS review' });
    expect(await screen.findByRole('button', { name: PICKED })).toBeInTheDocument();
  });

  it('says the plainer thing for a team without steps', async () => {
    answerTeams({ ...GIS, plan: undefined });
    setPendingTeam({ id: 't1', name: 'GIS review' });
    mount('native');
    expect(await screen.findByText("The lead agent will use GIS review's subagents if the work splits.")).toBeInTheDocument();
  });

  it('says nothing for a picked team that no longer exists', async () => {
    answerTeams();
    setPendingTeam({ id: 'gone', name: 'Old team' });
    mount('native');
    expect(await screen.findByRole('button', { name: 'Team: Old team. Change or remove.' })).toBeInTheDocument();
    await waitFor(() => expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}));
    await act(async () => {});
    expect(document.querySelector('[data-team-hint]')).toBeNull();
  });

  it('leaves a pick alone in a chat that is not on the built-in agent', async () => {
    setPendingTeam({ id: 't1', name: 'GIS review' });
    mount('claude');
    await act(async () => {});
    expect(screen.queryByRole('button', { name: /GIS review/ })).toBeNull();
    // It was not spent by the chat that cannot use it.
    expect(takePendingTeam()).toEqual({ id: 't1', name: 'GIS review' });
  });

  it('forgets a pick that nobody took in time', () => {
    vi.useFakeTimers();
    try {
      setPendingTeam({ id: 't1', name: 'GIS review' });
      vi.advanceTimersByTime(60_000);
      expect(takePendingTeam()).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('text a page left for a new chat (Try it on a skill)', () => {
  beforeEach(() => { clearPendingComposerText(); resetDraftAttachmentsForTests(); mocks.session.id = null; });

  it('puts /name in the composer of a new built-in chat once, sends nothing, and reads it as a command', async () => {
    setPendingComposerText('/release ');
    mount('native');
    await waitFor(() => expect(screen.getByRole('textbox')).toHaveTextContent('/release'));
    // The `/` detection ran on it, with the caret after the command, so Enter goes through the command.
    await waitFor(() => expect(mocks.noop).toHaveBeenCalledWith('/release ', '/release '.length));
    expect(takePendingComposerText()).toBeNull();
    expect(mocks.send.mock.calls.map(call => call[0])).not.toContain(MessageType.SEND_MESSAGE);
    cleanup();
    mount('native');
    await act(async () => {});
    expect(screen.getByRole('textbox')).not.toHaveTextContent('/release');
  });

  it('takes text left while the new chat composer is already on screen', async () => {
    mount('native');
    await act(async () => {});
    setPendingComposerText('/release ');
    await waitFor(() => expect(screen.getByRole('textbox')).toHaveTextContent('/release'));
  });

  it('leaves it for later in a chat that exists or a chat on another agent', async () => {
    mocks.session.id = 'session';
    setPendingComposerText('/release ');
    mount('native');
    await act(async () => {});
    expect(screen.getByRole('textbox')).not.toHaveTextContent('/release');
    cleanup();
    mocks.session.id = null;
    mount('claude');
    await act(async () => {});
    expect(screen.getByRole('textbox')).not.toHaveTextContent('/release');
    expect(takePendingComposerText()).toBe('/release ');
  });

  it('puts the command before words already in the draft, which become its words', () => {
    expect(prependToDraft('', '/release ')).toBe('/release ');
    expect(prependToDraft('  ', '/release ')).toBe('/release ');
    expect(prependToDraft('  v1.2', '/release ')).toBe('/release v1.2');
  });
});

describe('the first message of a chat started from a Jira issue', () => {
  const first = (workingDir = '/work/ai-bridge') => ({
    workingDir,
    text: 'Fix the empty-password crash on Android.',
    images: [{ fileName: 'shot.png', mimeType: 'image/png', base64: 'iVBORw0K', size: 6 }],
    files: [{ fileName: 'steps.txt', absolutePath: '/data/PRJ-1/2-steps.txt', size: 12 }],
  });
  beforeEach(() => {
    clearPendingFirstMessage();
    resetDraftAttachmentsForTests();
    mocks.session.id = null;
    mocks.sendMessage.mockResolvedValue(true);
  });

  it('is sent once by the new chat of its folder, with its picture and its file', async () => {
    setPendingFirstMessage(first());
    mount('native');
    await waitFor(() => expect(mocks.sendMessage).toHaveBeenCalledTimes(1));
    const [text, mode, context, attachments] = mocks.sendMessage.mock.calls[0];
    expect([text, mode, context]).toEqual(['Fix the empty-password crash on Android.', 'ask_before_edit', undefined]);
    expect(attachments.map((a: { displayLabel: string }) => a.displayLabel)).toEqual(['shot.png', 'steps.txt']);
    expect(attachments[0].dataUrl).toBe('data:image/png;base64,iVBORw0K');
    expect(attachments[1].absolutePath).toBe('/data/PRJ-1/2-steps.txt');
    expect(screen.getByRole('textbox')).not.toHaveTextContent('Fix the empty-password');
    cleanup();
    mount('native');
    await act(async () => {});
    expect(mocks.sendMessage).toHaveBeenCalledTimes(1);
  });

  it('leaves the picture out when the model takes none, once that is known', async () => {
    mocks.provider = provider(false);
    setPendingFirstMessage(first());
    mount('native');
    await waitFor(() => expect(mocks.sendMessage).toHaveBeenCalledTimes(1));
    const attachments = mocks.sendMessage.mock.calls[0][3];
    expect(attachments.map((a: { displayLabel: string }) => a.displayLabel)).toEqual(['steps.txt']);
  });

  it('waits for a chat of its own folder and is never sent into a chat that exists', async () => {
    setPendingFirstMessage(first('/work/site'));
    mount('native');
    await act(async () => {});
    cleanup();
    mocks.session.id = 'session';
    setPendingFirstMessage(first());
    mount('native');
    await act(async () => {});
    expect(mocks.sendMessage).not.toHaveBeenCalled();
    expect(takePendingFirstMessage('/work/ai-bridge')?.text).toBe('Fix the empty-password crash on Android.');
  });

  it('puts the text and the attachments in the composer when the send is refused', async () => {
    mocks.sendMessage.mockResolvedValue(false);
    setPendingFirstMessage(first());
    mount('native');
    await waitFor(() => expect(screen.getByRole('textbox')).toHaveTextContent('Fix the empty-password crash on Android.'));
    expect(await screen.findByText('steps.txt')).toBeTruthy();
  });
});

describe('the focus on arrival at a chat', () => {
  it('comes to the composer, unless the list of its scheduled messages opened with the chat', () => {
    vi.useFakeTimers();
    const list = document.createElement('div');
    list.tabIndex = -1;
    list.dataset.escapeLayer = 'scheduled-messages';
    document.body.append(list);
    try {
      mount('native');
      list.focus();
      act(() => { vi.advanceTimersByTime(100); });
      expect(list).toHaveFocus();
      list.blur();
      moveToChat('another');
      act(() => { vi.advanceTimersByTime(100); });
      expect(screen.getByRole('textbox')).toHaveFocus();
    } finally {
      list.remove();
      vi.useRealTimers();
    }
  });
});
