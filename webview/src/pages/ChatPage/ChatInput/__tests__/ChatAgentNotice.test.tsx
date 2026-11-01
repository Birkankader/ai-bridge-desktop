import { beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach } from 'vitest';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import type { HarnessId } from '@/shared';
import { ChatAgentNotice } from '../ChatAgentNotice';

const hoisted = vi.hoisted(() => ({
  sessionId: 'chat-1' as string | null,
  harness: 'native' as unknown,
  reset: vi.fn(),
}));

vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSessionId: hoisted.sessionId, resetToNewSession: hoisted.reset }),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ settings: { harness: hoisted.harness } }),
}));

const renderOn = (agent: HarnessId) => render(
  <ChatHarnessContext.Provider value={agent}><ChatAgentNotice /></ChatHarnessContext.Provider>,
);

beforeEach(() => {
  hoisted.sessionId = `chat-${Math.random()}`;
  hoisted.harness = 'native';
  hoisted.reset.mockClear();
});
afterEach(cleanup);

describe('ChatAgentNotice', () => {
  it('says the chat stays on its agent and offers a new chat on the default one', () => {
    renderOn('claude');
    expect(screen.getByText('This chat runs on Claude Code and stays on it. New chats use AI Bridge.')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'New chat with AI Bridge' }));
    expect(hoisted.reset).toHaveBeenCalledTimes(1);
  });

  it('says nothing when the chat is on the default agent', () => {
    renderOn('native');
    expect(screen.queryByRole('button', { name: /New chat/ })).toBeNull();
  });

  it('says nothing on a chat that has not started: it will run on the default', () => {
    hoisted.sessionId = null;
    renderOn('claude');
    expect(screen.queryByRole('button', { name: /New chat/ })).toBeNull();
  });

  it('stays closed for that chat once closed, and speaks again for another', () => {
    const first = renderOn('claude');
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('button', { name: /New chat/ })).toBeNull();

    first.unmount();
    renderOn('claude');
    expect(screen.queryByRole('button', { name: /New chat/ })).toBeNull();

    cleanup();
    hoisted.sessionId = 'chat-other';
    renderOn('claude');
    expect(screen.getByRole('button', { name: /New chat/ })).toBeInTheDocument();
  });
});
