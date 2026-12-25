import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType, type HarnessId } from '@/shared';
import { ChatHarnessContext } from '@/hooks/useChatHarness';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
const effort = vi.hoisted(() => ({
  supportsEffort: false, levels: ['low', 'medium', 'high'], current: 'auto', def: { label: 'Auto' }, ultracodeAvailable: false,
  ultracodeEnabled: false, isSaving: false, setLevel: vi.fn(), enableUltracode: vi.fn(),
}));
vi.mock('@/hooks/useEffort', () => ({ useEffort: () => effort }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ currentSessionId: 'chat-1' }) }));

import { ModeSelectPanel } from '../ModeSelectPanel';

const remembered = { edits: true, commands: 2, git: 0, webHosts: ['example.com'], webSearches: 0, mcp: 1, rules: [] as string[] };
const nothing = { edits: false, commands: 0, git: 0, webHosts: [], webSearches: 0, mcp: 0, rules: [] };
let current: typeof remembered | typeof nothing;

function draw(harness: HarnessId) {
  return render(
    <ChatHarnessContext.Provider value={harness}>
      <ModeSelectPanel modes={['plan']} currentMode="plan" onSelect={vi.fn()} />
    </ChatHarnessContext.Provider>,
  );
}

beforeEach(() => {
  current = remembered;
  effort.supportsEffort = false;
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_NATIVE_CHAT_GRANTS) return current;
    if (type === MessageType.CLEAR_NATIVE_CHAT_GRANTS) { current = nothing; return { status: 'ok' }; }
    throw new Error(`unexpected ${type}`);
  });
});

describe('the keyboard in the permission modes', () => {
  it('starts on the mode in force and goes along the modes and what is under them', async () => {
    const onSelect = vi.fn();
    render(
      <ChatHarnessContext.Provider value="native">
        <ModeSelectPanel modes={['ask_before_edit', 'auto_edit', 'plan']} currentMode="auto_edit" onSelect={onSelect} />
      </ChatHarnessContext.Provider>,
    );
    const forget = await screen.findByRole('button', { name: 'Forget' });
    const [ask, edit, plan] = screen.getAllByRole('button').filter(button => button.hasAttribute('aria-pressed'));
    expect(edit).toHaveFocus();
    expect(edit).toHaveAttribute('aria-pressed', 'true');
    expect(plan).toHaveAttribute('aria-pressed', 'false');

    const press = (key: string) => fireEvent.keyDown(document.activeElement!, { key });
    press('ArrowDown');
    expect(plan).toHaveFocus();
    press('ArrowDown');
    expect(forget).toHaveFocus();
    press('ArrowDown');
    expect(ask).toHaveFocus();
    press('ArrowUp');
    expect(forget).toHaveFocus();
    press('Home');
    expect(ask).toHaveFocus();
    press('End');
    expect(forget).toHaveFocus();
    // Every other key is the browser's, Tab above all.
    expect(press('Tab')).toBe(true);
    expect(onSelect).not.toHaveBeenCalled();
  });

  // The slider's own arrows change the effort and save it at once.
  it('does not walk onto the effort slider under the modes', () => {
    effort.supportsEffort = true;
    render(
      <ChatHarnessContext.Provider value="claude">
        <ModeSelectPanel modes={['ask_before_edit', 'plan']} currentMode="plan" onSelect={vi.fn()} />
      </ChatHarnessContext.Provider>,
    );
    const slider = screen.getByRole('slider');
    const walked = Array.from({ length: 6 }, () => {
      fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
      return document.activeElement;
    });
    expect(walked).not.toContain(slider);
    expect(effort.setLevel).not.toHaveBeenCalled();
    // It keeps its own keys for whoever tabs to it.
    slider.focus();
    fireEvent.keyDown(slider, { key: 'End' });
    expect(effort.setLevel).toHaveBeenCalledWith('high');
  });
});

describe('the permission-mode picker footer of a built-in chat', () => {
  it('counts what the chat remembers and forgets it all on request', async () => {
    draw('native');
    // edits (1) + commands (2) + one host + one MCP tool.
    const summary = await screen.findByText('Allowed in this chat: 5');
    expect(summary).toHaveAttribute('title', expect.stringContaining('example.com'));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_CHAT_GRANTS, { sessionId: 'chat-1' });
    fireEvent.click(screen.getByRole('button', { name: 'Forget' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.CLEAR_NATIVE_CHAT_GRANTS, { sessionId: 'chat-1' }));
    expect(await screen.findByText('This chat will ask again.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Forget' })).toBeNull();
  });

  it('is hidden while nothing is remembered', async () => {
    current = nothing;
    draw('native');
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_CHAT_GRANTS, { sessionId: 'chat-1' }));
    expect(screen.queryByTestId('chat-grants-row')).toBeNull();
  });

  it('does not exist for a chat on an external agent', () => {
    draw('claude');
    expect(bridge.send).not.toHaveBeenCalled();
    expect(screen.queryByTestId('chat-grants-row')).toBeNull();
  });
});
