import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';
import { SettingsProvider } from '@/contexts/SettingsContext';
import { ChatInputStateProvider } from '@/contexts/ChatInputStateContext';
import { ChatInputFocusProvider } from '@/contexts/ChatInputFocusContext';
import { DEFAULT_SETTINGS, type EnterWhileRunning } from '@/types/settings';
import { SessionState } from '@/types';
import { MessageType } from '@/shared';
import { ChatInput } from '../index';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), subscribe: vi.fn(() => () => {}), inputRef: { current: '' },
  active: false, stop: vi.fn(), noop: vi.fn(), submit: vi.fn(), prewarm: vi.fn(),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send, subscribe: mocks.subscribe, isConnected: true }) }));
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
vi.mock('../hooks/useInputHistory', () => ({ useInputHistory: () => ({ pushToHistory: mocks.noop, navigateUp: mocks.noop, navigateDown: mocks.noop, resetHistory: mocks.noop }) }));
vi.mock('@/hooks/useEditorContext', () => ({ useEditorContext: () => {} }));
vi.mock('@/hooks/useBackgroundTaskActions', () => ({ useBackgroundTaskActions: () => ({ runningCount: 0, cancelAllRunning: mocks.noop }) }));
vi.mock('@/components/ConfirmDialog/useConfirmDialog', () => ({ useConfirmDialog: () => ({ confirmDialog: null, confirm: mocks.noop }) }));
vi.mock('../ContextWindowTag', () => ({ ContextWindowTag: () => null }));
vi.mock('../IdeSelectionTag', () => ({ IdeSelectionTag: () => null }));
vi.mock('../ModelTag', () => ({ ModelTag: () => null }));
vi.mock('../AttachMenu', () => ({ AttachMenu: () => null }));
vi.mock('@/pages/ChatPage/ModelSwitchOverlay', () => ({ ModelSwitchOverlay: () => null, SWITCH_MODEL_EVENT: 'switch-model' }));

/** Settings the mocked core answers with; the composer reads both keys from them. */
let settings: { enterWhileRunning?: EnterWhileRunning; useCtrlEnterToSend: boolean };
let settingsRead: boolean;

beforeEach(() => {
  vi.clearAllMocks(); localStorage.clear(); mocks.inputRef.current = '';
  mocks.active = false; settingsRead = false;
  settings = { useCtrlEnterToSend: false };
  mocks.submit.mockResolvedValue(true);
  mocks.send.mockImplementation(async (type) => {
    if (type === MessageType.GET_SETTINGS) {
      settingsRead = true;
      return { status: 'ok', settings: { ...DEFAULT_SETTINGS, ...settings }, overrides: [] };
    }
    return { status: 'ok' };
  });
});

/** Mounts the composer with a draft once the settings above have been read. */
async function mountWithDraft() {
  render(<QueryClientProvider client={createTestQueryClient()}><SettingsProvider>
    <ChatInputStateProvider inputRef={mocks.inputRef}><ChatInputFocusProvider>
      <ChatInput />
    </ChatInputFocusProvider></ChatInputStateProvider>
  </SettingsProvider></QueryClientProvider>);
  await waitFor(() => expect(settingsRead).toBe(true));
  // The answer reaches the composer a tick after the request leaves.
  await new Promise(resolve => setTimeout(resolve, 0));
  const input = screen.getByRole('textbox');
  fireEvent.input(input, { target: { textContent: 'follow-up' } });
  return input;
}

/** The delivery the last submit carried: the fourth argument of the stream context's handleSubmit. */
const delivery = () => mocks.submit.mock.calls[mocks.submit.mock.calls.length - 1]?.[3];

describe('the composer picks a delivery for a message sent while a reply runs', () => {
  it.each([false, true])('Alt+Enter stops the reply and sends (Ctrl+Enter sends: %s)', async ctrl => {
    mocks.active = true; settings.useCtrlEnterToSend = ctrl;
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13, altKey: true });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBe('interrupt');
  });

  it('Alt+Enter sends like Enter when no reply runs', async () => {
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13, altKey: true });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBeUndefined();
  });

  it('plain Enter follows the "while a reply is running" setting', async () => {
    mocks.active = true; settings.enterWhileRunning = 'steer';
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBe('steer');
  });

  it('plain Enter only queues by default', async () => {
    mocks.active = true;
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBeUndefined();
  });

  it('the setting applies to Ctrl+Enter too when that sends', async () => {
    mocks.active = true; settings.enterWhileRunning = 'interrupt'; settings.useCtrlEnterToSend = true;
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13 });
    expect(mocks.submit).not.toHaveBeenCalled();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13, ctrlKey: true });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBe('interrupt');
  });

  // Pinned decision: Alt on top of any key that sends means "stop the reply", so Ctrl+Alt+Enter
  // interrupts in both send-key modes (Ctrl+Enter sends in either).
  it('Ctrl+Alt+Enter interrupts when Ctrl+Enter is the send key', async () => {
    mocks.active = true; settings.useCtrlEnterToSend = true;
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13, ctrlKey: true, altKey: true });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBe('interrupt');
  });

  it('Ctrl+Alt+Enter interrupts when Enter is the send key too', async () => {
    mocks.active = true;
    const input = await mountWithDraft();
    fireEvent.keyDown(input, { key: 'Enter', keyCode: 13, ctrlKey: true, altKey: true });
    await waitFor(() => expect(mocks.submit).toHaveBeenCalledOnce());
    expect(delivery()).toBe('interrupt');
  });
});
