import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SettingsProvider } from '@/contexts/SettingsContext';
import { ChatInputStateProvider } from '@/contexts/ChatInputStateContext';
import { ChatInputFocusProvider } from '@/contexts/ChatInputFocusContext';
import { EffortSelect } from '@/components/EffortSlider/EffortSelect';
import { DEFAULT_SETTINGS } from '@/types/settings';
import { SessionState } from '@/types';
import { MessageType } from '@/shared';
import { ChatInput } from '../index';
import { insertIntoComposer, restoreToComposer } from '../composerEvents';
import { requestComposerPanel, takeComposerPanelRequest } from '../composerPanelRequest';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import { chooseValue } from '@/components/Select/__tests__/choose';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), subscribe: vi.fn(() => () => {}), inputRef: { current: '' },
  active: false, native: null as { group: { status: string } } | null, stop: vi.fn(), noop: vi.fn(), saveClaude: vi.fn(), refreshClaude: vi.fn(), prewarm: vi.fn(), openPalette: vi.fn(),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: true }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/project' }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({
  workingDirectory: '/project', currentSessionId: 'session', sessionState: SessionState.Idle,
  inputMode: 'ask_before_edit', availableModes: ['ask_before_edit'], cycleInputMode: mocks.noop, setInputMode: mocks.noop,
}) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({
  handleSubmit: () => mocks.send(MessageType.SEND_MESSAGE, { message: mocks.inputRef.current }),
  isStreaming: mocks.active, isBusy: mocks.active, stop: mocks.stop, error: null, prewarm: mocks.prewarm,
}) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({
  settings: {}, overrides: [], updateSetting: mocks.noop, updateSettingWithScope: mocks.saveClaude, refreshSettings: mocks.refreshClaude,
}) }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => 'opus' }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { models: [
  { value: 'opus', displayName: 'Opus', supportsEffort: true, supportedEffortLevels: ['low', 'high'] },
] } } } }) }));
vi.mock('@/commandPalette/hooks/useCommandPalette', () => ({ useCommandPalette: () => ({
  sections: [], showSlashCommands: false, handleSlashKeyDown: () => false, detectSlashCommand: mocks.noop,
  handleSlashButtonClick: mocks.openPalette, closePanel: mocks.noop,
}) }));
vi.mock('../hooks/useMention', () => ({ useMention: () => ({ isActive: false, detectMention: mocks.noop }) }));
vi.mock('../hooks/useInputHistory', () => ({ useInputHistory: () => ({ pushToHistory: mocks.noop, navigateUp: mocks.noop, navigateDown: mocks.noop, resetHistory: mocks.noop }) }));
vi.mock('@/hooks/useEditorContext', () => ({ useEditorContext: () => {} }));
vi.mock('@/contexts/NativeTasksContext', () => ({ useNativeTasks: () => mocks.native }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({ useBackgroundTaskActions: () => ({ runningCount: 0, cancelAllRunning: mocks.noop }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({ useConfirmDialog: () => ({ confirmDialog: null, confirm: mocks.noop }) }));
vi.mock('../ContextWindowTag', () => ({ ContextWindowTag: () => null }));
vi.mock('../ChatAgentMissingNotice', () => ({ ChatAgentMissingNotice: () => null }));
vi.mock('../IdeSelectionTag', () => ({ IdeSelectionTag: () => null }));
vi.mock('../ModelTag', () => ({ ModelTag: () => null }));
vi.mock('../AttachMenu', () => ({ AttachMenu: () => null }));
vi.mock('@/pages/ChatPage/ModelSwitchOverlay', () => ({ ModelSwitchOverlay: () => null, SWITCH_MODEL_EVENT: 'switch-model' }));

let stored: string;
let releaseSave: () => void;
let rejectSave: (error: Error) => void;
const sentEfforts: string[] = [];
const sendCalls = () => mocks.send.mock.calls.filter(([type]) => type === MessageType.SEND_MESSAGE);

beforeEach(() => {
  vi.clearAllMocks(); mocks.active = false; mocks.native = null; localStorage.clear(); mocks.inputRef.current = '';
  stored = 'low'; sentEfforts.length = 0;
  const pending = new Promise<void>((resolve, reject) => { releaseSave = resolve; rejectSave = reject; });
  mocks.refreshClaude.mockResolvedValue(undefined);
  mocks.send.mockImplementation(async (type, payload) => {
    if (type === MessageType.GET_SETTINGS) return { status: 'ok', settings: { ...DEFAULT_SETTINGS, reasoningEffort: stored }, overrides: ['reasoningEffort'] };
    if (type === MessageType.SAVE_SETTINGS) { await pending; stored = payload.value; return { status: 'ok' }; }
    if (type === MessageType.SEND_MESSAGE) sentEfforts.push(stored);
    return { status: 'ok' };
  });
});

function mount() {
  render(<QueryClientProvider client={createTestQueryClient()}><SettingsProvider>
    <ChatInputStateProvider inputRef={mocks.inputRef}><ChatInputFocusProvider>
      <EffortSelect /><ChatInput />
    </ChatInputFocusProvider></ChatInputStateProvider>
  </SettingsProvider></QueryClientProvider>);
}

/** The prewarm hook starts a CLI only for a Claude chat; the built-in one needs none. */
function mountClaude() {
  render(<ChatHarnessContext.Provider value="claude">
    <QueryClientProvider client={createTestQueryClient()}><SettingsProvider>
      <ChatInputStateProvider inputRef={mocks.inputRef}><ChatInputFocusProvider>
        <EffortSelect /><ChatInput />
      </ChatInputFocusProvider></ChatInputStateProvider>
    </SettingsProvider></QueryClientProvider>
  </ChatHarnessContext.Provider>);
}

describe('composer waits for the chosen effort to finish saving', () => {
  it.each(['Enter', 'button'])('preserves the editable draft and blocks %s until a slow SAVE_SETTINGS is acknowledged', async (method) => {
    mount();
    const input = screen.getByRole('textbox');
    const select = screen.getByRole('combobox', { name: 'Thinking level' });
    await waitFor(() => expect(select).toHaveValue('low'));
    chooseValue(select, 'high');
    fireEvent.input(input, { target: { textContent: 'Draft edited while saving' } });
    const send = screen.getByTitle('Send message');
    expect(input).toHaveAttribute('contenteditable', 'plaintext-only');
    expect(send).toBeDisabled();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    fireEvent.click(send);
    expect(sendCalls()).toHaveLength(0);
    expect(input).toHaveTextContent('Draft edited while saving');
    expect(screen.getAllByRole('status').some((element) => element.textContent === 'Saving…')).toBe(true);
    await act(async () => { releaseSave(); });
    await waitFor(() => expect(send).toBeEnabled());
    if (method === 'Enter') fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    else fireEvent.click(send);
    expect(sendCalls()).toHaveLength(1);
    expect(sendCalls()[0][1]).toEqual({ message: 'Draft edited while saving' });
    expect(sentEfforts).toEqual(['high']);
  });

  it('re-enables sending under the rolled-back level when saving fails and keeps the error visible', async () => {
    mount(); const input = screen.getByRole('textbox');
    await waitFor(() => expect(screen.getByRole('combobox')).toHaveValue('low'));
    chooseValue(screen.getByRole('combobox'), 'high');
    fireEvent.input(input, { target: { textContent: 'Keep this draft' } });
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    expect(sendCalls()).toHaveLength(0);
    await act(async () => { rejectSave(new Error('Slow disk failed')); });
    await waitFor(() => expect(screen.getByTitle('Send message')).toBeEnabled());
    expect(screen.getAllByRole('alert').some((element) => element.textContent?.includes('Could not save'))).toBe(true);
    fireEvent.click(screen.getByTitle('Send message'));
    expect(sendCalls()).toHaveLength(1);
    expect(sentEfforts).toEqual(['low']);
  });
});

describe('text handed to the composer', () => {
  // Quick requests from the palette and "Quote in reply" from the context menu.
  it.each(['', 'Keep my draft'])('appends without auto-sending or erasing draft %j', async draft => {
    mount();
    const input = screen.getByRole('textbox');
    if (draft) fireEvent.input(input, { target: { textContent: draft } });
    const request = 'Explain how the code in the file I mention works and the important decisions behind it.';
    act(() => insertIntoComposer(request));
    await waitFor(() => expect(input.textContent).toBe(draft ? draft + '\n\n' + request : request));
    expect(sendCalls()).toHaveLength(0);
    await waitFor(() => expect(input).toHaveFocus());
  });

  // Stop before a reply: the message comes back first, what was typed since stays after it.
  it.each(['', 'Typed since'])('puts a stopped message back before draft %j', async draft => {
    mount();
    const input = screen.getByRole('textbox');
    if (draft) fireEvent.input(input, { target: { textContent: draft } });
    act(() => restoreToComposer({ sessionId: 'session', text: 'Stopped too soon', attachments: [
      { type: 'file', fileName: `notes-${draft.length}.txt`, absolutePath: `/chat/files/notes-${draft.length}.txt` },
    ] }));
    await waitFor(() => expect(input.textContent).toBe(draft ? 'Stopped too soon\n\n' + draft : 'Stopped too soon'));
    expect(await screen.findByText(`notes-${draft.length}.txt`)).toBeInTheDocument();
    expect(sendCalls()).toHaveLength(0);
  });

  it('leaves the composer of another chat alone', async () => {
    mount();
    const input = screen.getByRole('textbox');
    act(() => restoreToComposer({ sessionId: 'other', text: 'Not here', attachments: [] }));
    await act(async () => { await new Promise(resolve => setTimeout(resolve, 20)); });
    expect(input.textContent).toBe('');
  });
});

describe('composer toolbar', () => {
  it('has one labelled entry to commands and settings, and no hidden-options toggle', () => {
    mount();
    expect(screen.queryByRole('button', { name: 'More options' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: '/' })).not.toBeInTheDocument();
    const commands = screen.getByRole('button', { name: 'Commands and settings' });
    fireEvent.mouseDown(commands);
    fireEvent.click(commands);
    expect(mocks.openPalette).toHaveBeenCalledOnce();
  });
});

describe('composer panel shortcuts', () => {
  it('opens the command panel on a request (Ctrl+Shift+P)', async () => {
    mount();
    act(() => requestComposerPanel('slash'));
    await waitFor(() => expect(mocks.openPalette).toHaveBeenCalled());
  });

  it('puts the caret behind an @ on a file request (Ctrl+P), and takes the request once', async () => {
    mount();
    const input = screen.getByRole('textbox');
    act(() => requestComposerPanel('mention'));
    await waitFor(() => expect(input).toHaveTextContent('@'));
    await waitFor(() => expect(input).toHaveFocus());
    expect(takeComposerPanelRequest()).toBeNull();
  });
});

describe('minimal composer', () => {
  it('collapses without unmounting or losing the draft, then restores focus', async () => {
    mount();
    const input = screen.getByRole('textbox');
    fireEvent.input(input, { target: { textContent: 'Preserve my draft' } });
    fireEvent.click(screen.getByRole('button', { name: 'Collapse the message box' }));
    expect(input).not.toBeVisible();
    expect(input).toBeInTheDocument();
    expect(screen.getByText('Draft saved')).toBeVisible();
    expect(sendCalls()).toHaveLength(0);
    fireEvent.click(screen.getByRole('button', { name: /Write a message/ }));
    await waitFor(() => expect(input).toHaveFocus());
    expect(input).toHaveTextContent('Preserve my draft');
    expect(screen.getByRole('button', { name: 'Collapse the message box' })).toHaveAttribute('aria-expanded', 'true');
  });
});


describe('active composer controls', () => {
  it('keeps Stop visible beside Add to queue while a follow-up is being written', () => {
    mocks.active = true; mount();
    fireEvent.input(screen.getByRole('textbox'), { target: { textContent: 'follow-up' } });
    expect(screen.getByTitle('Stop generating')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Add to queue' })).toBeVisible();
    fireEvent.click(screen.getByTitle('Stop generating'));
    expect(mocks.stop).toHaveBeenCalledOnce();
  });

  it('names the children on Stop while a built-in turn has them running', () => {
    mocks.active = true; mocks.native = { group: { status: 'running' } }; mount();
    fireEvent.click(screen.getByRole('button', { name: 'Stop response and all subtasks' }));
    expect(mocks.stop).toHaveBeenCalledOnce();
  });

  it('Escape closes the mode menu without stopping work, and stops only after the menu is closed', () => {
    mocks.active = true; mount();
    fireEvent.click(screen.getByRole('button', { name: /Ask before edits/ }));
    fireEvent.keyDown(document, { key: 'Escape' });
    expect(mocks.stop).not.toHaveBeenCalled();
    // The same press, still held.
    fireEvent.keyDown(window, { key: 'Escape', repeat: true });
    expect(mocks.stop).not.toHaveBeenCalled();
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(mocks.stop).toHaveBeenCalledOnce();
  });

  it('does not stop work while an overlay owns Escape', () => {
    mocks.active = true; mount();
    const overlay = document.createElement('div'); overlay.dataset.escapeLayer = 'settings';
    document.body.append(overlay);
    fireEvent.keyDown(window, { key: 'Escape' });
    overlay.remove();
    expect(mocks.stop).not.toHaveBeenCalled();
  });
});

describe('starting Claude while the user types', () => {
  it('prewarms once a draft has settled, not on every keystroke and not during a running turn', async () => {
    mountClaude();
    const input = screen.getByRole('textbox');
    vi.useFakeTimers();
    try {
      fireEvent.input(input, { target: { textContent: 'F' } });
      act(() => { vi.advanceTimersByTime(200); });
      fireEvent.input(input, { target: { textContent: 'Fix the login' } });
      expect(mocks.prewarm).not.toHaveBeenCalled();
      act(() => { vi.advanceTimersByTime(400); });
      expect(mocks.prewarm).toHaveBeenCalledOnce();
      fireEvent.input(input, { target: { textContent: 'Fix the login bug' } });
      act(() => { vi.advanceTimersByTime(1000); });
      expect(mocks.prewarm).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });

  it('does not prewarm an empty composer or while Claude is already working', () => {
    mocks.active = true;
    mountClaude();
    vi.useFakeTimers();
    try {
      fireEvent.input(screen.getByRole('textbox'), { target: { textContent: 'Queue this next' } });
      act(() => { vi.advanceTimersByTime(1000); });
      expect(mocks.prewarm).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });
});
