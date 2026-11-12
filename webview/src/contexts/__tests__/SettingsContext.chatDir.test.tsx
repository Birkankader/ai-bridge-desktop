import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, waitFor, act, cleanup } from '@testing-library/react';
import { ReactNode, useState } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { MessageType } from '@/shared';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

const CHATS = '/home/me/AI Bridge Chats';
const hoisted = vi.hoisted(() => ({ send: vi.fn(), dir: '/proj' }));

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ isConnected: true, send: hoisted.send, subscribe: () => () => {} }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: hoisted.dir }),
}));

import { SettingsProvider, useSettings } from '../SettingsContext';

let current: ReturnType<typeof useSettings>;
function Consumer() {
  current = useSettings();
  return null;
}
function Wrapper({ children }: { children: ReactNode }) {
  const [client] = useState(() => createTestQueryClient());
  return (
    <QueryClientProvider client={client}>
      <SettingsProvider>{children}</SettingsProvider>
    </QueryClientProvider>
  );
}

describe('the folder of the chats without a project', () => {
  let answerChats: (value: unknown) => void = () => {};
  beforeEach(() => {
    hoisted.dir = '/proj';
    hoisted.send.mockReset();
    // The core's answer: the folder always, and the flag when the read was about that folder.
    hoisted.send.mockImplementation((type: string, payload?: { workingDir?: string }) => {
      if (type !== MessageType.GET_SETTINGS) return Promise.resolve({});
      if (payload?.workingDir !== CHATS) return Promise.resolve({ status: 'ok', settings: {}, overrides: [], chatDir: CHATS });
      return new Promise((resolve) => { answerChats = resolve; });
    });
  });
  afterEach(() => cleanup());

  it('is known, and the window is in it, before the settings of that folder answer', async () => {
    const view = render(<Consumer />, { wrapper: Wrapper });
    await waitFor(() => expect(current.chatDir).toBe(CHATS));
    expect(current.chatWithoutFolder).toBe(false);

    // The window moves to the chat folder: its settings are asked for and have not answered.
    hoisted.dir = CHATS;
    view.rerender(<Consumer />);
    expect(current.chatDir).toBe(CHATS);
    expect(current.chatWithoutFolder).toBe(true);

    await act(async () => { answerChats({ status: 'ok', settings: {}, overrides: [], chatDir: CHATS, chatWithoutFolder: true }); });
    expect(current.chatWithoutFolder).toBe(true);

    hoisted.dir = '/proj';
    view.rerender(<Consumer />);
    expect(current.chatWithoutFolder).toBe(false);
  });
});
