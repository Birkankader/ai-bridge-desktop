import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SettingsProvider } from '@/contexts/SettingsContext';
import { ChatInputStateProvider } from '@/contexts/ChatInputStateContext';
import { ChatInputFocusProvider } from '@/contexts/ChatInputFocusContext';
import { DEFAULT_SETTINGS } from '@/types/settings';
import { SessionState } from '@/types';
import { MessageType } from '@/shared';
import { ChatInput } from '../index';
import { usePromptSuggestion } from '../hooks/usePromptSuggestion';

type Handler = (message: { payload?: unknown }) => void;

const mocks = vi.hoisted(() => ({
  send: vi.fn(), handlers: new Map<string, Set<(message: { payload?: unknown }) => void>>(),
  inputRef: { current: '' }, active: false, noop: vi.fn(), submit: vi.fn(), prewarm: vi.fn(), stop: vi.fn(),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({
  send: mocks.send, isConnected: true,
  subscribe: (type: string, handler: Handler) => {
    const set = mocks.handlers.get(type) ?? new Set();
    set.add(handler);
    mocks.handlers.set(type, set);
    return () => { set.delete(handler); };
  },
}) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory: '/project' }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({
  workingDirectory: '/project', currentSessionId: 'session', sessionState: SessionState.Idle,
  inputMode: 'ask_before_edit', availableModes: ['ask_before_edit'], cycleInputMode: mocks.noop, setInputMode: mocks.noop,
}) }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({
  handleSubmit: mocks.submit,
  isStreaming: mocks.active, isBusy: mocks.active, stop: mocks.stop, error: null, prewarm: mocks.prewarm,
}) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({
  settings: {}, overrides: [], updateSetting: mocks.noop, updateSettingWithScope: mocks.noop, refreshSettings: mocks.noop,
}) }));
vi.mock('@/hooks/useCurrentModel', () => ({ useCurrentModel: () => 'opus' }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfig: () => ({ controlResponse: { response: { response: { models: [] } } } }) }));
vi.mock('@/commandPalette/hooks/useCommandPalette', () => ({ useCommandPalette: () => ({
  sections: [], showSlashCommands: false, handleSlashKeyDown: () => false, detectSlashCommand: mocks.noop,
  handleSlashButtonClick: mocks.noop, closePanel: mocks.noop,
}) }));
vi.mock('../hooks/useMention', () => ({ useMention: () => ({ isActive: false, detectMention: mocks.noop }) }));
vi.mock('../hooks/useInputHistory', () => ({ useInputHistory: () => ({ pushToHistory: mocks.noop, navigateUp: () => null, navigateDown: () => null, resetHistory: mocks.noop }) }));
vi.mock('@/hooks/useEditorContext', () => ({ useEditorContext: () => {} }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({ useBackgroundTaskActions: () => ({ runningCount: 0, cancelAllRunning: mocks.noop }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({ useConfirmDialog: () => ({ confirmDialog: null, confirm: mocks.noop }) }));
vi.mock('../ContextWindowTag', () => ({ ContextWindowTag: () => null }));
vi.mock('../ModelTag', () => ({ ModelTag: () => null }));
vi.mock('../AttachMenu', () => ({ AttachMenu: () => null }));
vi.mock('@/pages/ChatPage/ModelSwitchOverlay', () => ({ ModelSwitchOverlay: () => null, SWITCH_MODEL_EVENT: 'switch-model' }));

let settingsRead: boolean;

beforeEach(() => {
  vi.clearAllMocks(); localStorage.clear(); mocks.inputRef.current = ''; mocks.handlers.clear();
  mocks.active = false; settingsRead = false;
  mocks.submit.mockResolvedValue(true);
  mocks.send.mockImplementation(async (type) => {
    if (type === MessageType.GET_SETTINGS) {
      settingsRead = true;
      return { status: 'ok', settings: { ...DEFAULT_SETTINGS }, overrides: [] };
    }
    return { status: 'ok' };
  });
});

function composer() {
  return (
    <QueryClientProvider client={createTestQueryClient()}><SettingsProvider>
      <ChatInputStateProvider inputRef={mocks.inputRef}><ChatInputFocusProvider>
        <ChatInput />
      </ChatInputFocusProvider></ChatInputStateProvider>
    </SettingsProvider></QueryClientProvider>
  );
}

async function mount() {
  const view = render(composer());
  await waitFor(() => expect(settingsRead).toBe(true));
  await new Promise(resolve => setTimeout(resolve, 0));
  return { ...view, input: screen.getByRole('textbox') };
}

function suggest(payload: Record<string, unknown>) {
  act(() => {
    for (const handler of mocks.handlers.get(MessageType.PROMPT_SUGGESTION) ?? []) handler({ payload });
  });
}

const hint = () => document.querySelector('[data-prompt-suggestion]');

describe('the suggested next message in the composer', () => {
  it('shows greyed out in the empty box, and Tab puts it in the box without sending it', async () => {
    const { input } = await mount();
    suggest({ sessionId: 'session', runId: 'r1', suggestion: 'Run the tests' });
    expect(input.getAttribute('data-placeholder')).toBe('Run the tests');
    expect(hint()).not.toBeNull();
    expect(screen.getByRole('button', { name: /Run the tests/ })).toBeTruthy();

    fireEvent.keyDown(input, { key: 'Tab' });
    await waitFor(() => expect(input.textContent).toBe('Run the tests'));
    expect(mocks.submit).not.toHaveBeenCalled();
    expect(hint()).toBeNull();

    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
  });

  it('the right arrow and the hint take it too', async () => {
    const { input } = await mount();
    suggest({ sessionId: 'session', runId: 'r1', suggestion: 'Commit this' });
    fireEvent.keyDown(input, { key: 'ArrowRight' });
    await waitFor(() => expect(input.textContent).toBe('Commit this'));

    fireEvent.input(input, { target: { textContent: '' } });
    suggest({ sessionId: 'session', runId: 'r2', suggestion: 'Push it' });
    fireEvent.click(screen.getByRole('button', { name: /Push it/ }));
    await waitFor(() => expect(input.textContent).toBe('Push it'));
  });

  it('typing dismisses it for good', async () => {
    const { input } = await mount();
    suggest({ sessionId: 'session', runId: 'r1', suggestion: 'Run the tests' });
    fireEvent.input(input, { target: { textContent: 'n' } });
    fireEvent.input(input, { target: { textContent: '' } });
    expect(input.getAttribute('data-placeholder')).not.toBe('Run the tests');
    expect(hint()).toBeNull();
    // Without a suggestion Tab is the browser's again.
    const tab = fireEvent.keyDown(input, { key: 'Tab' });
    expect(tab).toBe(true);
    expect(input.textContent).toBe('');
  });

  it('is not offered for another chat or over a draft', async () => {
    const { input } = await mount();
    suggest({ sessionId: 'other', runId: 'r1', suggestion: 'Not mine' });
    expect(hint()).toBeNull();

    fireEvent.input(input, { target: { textContent: 'my own words' } });
    suggest({ sessionId: 'session', runId: 'r2', suggestion: 'Over a draft' });
    fireEvent.input(input, { target: { textContent: '' } });
    expect(hint()).toBeNull();
  });
});

describe('usePromptSuggestion', () => {
  it('a turn that starts takes it away, and it does not come back when that turn ends', () => {
    const { result, rerender } = renderHook(
      ({ busy }) => usePromptSuggestion({ sessionId: 'session', busy, value: '' }),
      { initialProps: { busy: false } },
    );
    suggest({ sessionId: 'session', runId: 'r1', suggestion: 'Run the tests' });
    expect(result.current.suggestion).toBe('Run the tests');
    rerender({ busy: true });
    expect(result.current.suggestion).toBeNull();
    rerender({ busy: false });
    expect(result.current.suggestion).toBeNull();
  });

  it('another chat starts without one', () => {
    const { result, rerender } = renderHook(
      ({ sessionId }) => usePromptSuggestion({ sessionId, busy: false, value: '' }),
      { initialProps: { sessionId: 'session' } },
    );
    suggest({ sessionId: 'session', runId: 'r1', suggestion: 'Run the tests' });
    rerender({ sessionId: 'next' });
    expect(result.current.suggestion).toBeNull();
    suggest({ sessionId: 'session', runId: 'r2', suggestion: 'Late' });
    expect(result.current.suggestion).toBeNull();
  });
});
