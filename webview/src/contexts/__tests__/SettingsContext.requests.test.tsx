import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, waitFor, act, cleanup } from '@testing-library/react';
import { ReactNode, useState } from 'react';
import { QueryClientProvider } from '@tanstack/react-query';
import { MessageType } from '@/shared';
import { SettingKey } from '@/types/settings';
import { createTestQueryClient } from '@/hooks/queries/__tests__/testQueryClient';

type PushHandler = (message: { payload?: Record<string, unknown> }) => void;
const subscribed = new Map<string, PushHandler>();
const { mockSend } = vi.hoisted(() => ({ mockSend: vi.fn() }));

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send: mockSend,
    subscribe: (type: string, handler: PushHandler) => {
      subscribed.set(type, handler);
      return () => { subscribed.delete(type); };
    },
  }),
}));

vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/proj' }),
}));

import { SettingsProvider, useSettings, useLoadScopeSettings } from '../SettingsContext';

let current: ReturnType<typeof useSettings>;
function Consumer() {
  current = useSettings();
  return null;
}

/** What the settings page does: it edits one scope, so it loads that scope. */
function ScopeConsumer() {
  useLoadScopeSettings();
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

const gets = () => mockSend.mock.calls.filter((c) => c[0] === MessageType.GET_SETTINGS);
const mergedGets = () => gets().filter((c) => !(c[1] as { scope?: string })?.scope);
const scopeGets = () => gets().filter((c) => (c[1] as { scope?: string })?.scope);

describe('SettingsContext requests', () => {
  beforeEach(() => {
    subscribed.clear();
    mockSend.mockReset();
    mockSend.mockImplementation(async (type: string, payload?: Record<string, unknown>) => {
      if (type === MessageType.SAVE_SETTINGS) {
        // Like the backend: the merged view is broadcast before the save is acknowledged.
        subscribed.get(MessageType.SETTINGS_CHANGED)?.({
          payload: { settings: { [payload!.key as string]: payload!.value }, overrides: [], workingDir: '/proj' },
        });
      }
      return { status: 'ok', settings: {}, overrides: [] };
    });
  });

  // The bridge mock hands out a new `subscribe` per render, so a provider left
  // mounted by an earlier test would keep re-registering its own handlers.
  afterEach(() => cleanup());

  it('reads only the merged view when no settings page is open', async () => {
    render(<Consumer />, { wrapper: Wrapper });

    await waitFor(() => expect(mergedGets()).toHaveLength(1));
    await act(async () => {});
    expect(scopeGets()).toHaveLength(0);
  });

  it('reads the selected scope while the settings page is mounted', async () => {
    const view = render(<><Consumer /><ScopeConsumer /></>, { wrapper: Wrapper });

    await waitFor(() => expect(scopeGets()).toHaveLength(1));
    expect(scopeGets()[0][1]).toEqual({ workingDir: '/proj', scope: 'global' });

    view.rerender(<Consumer />);
    await act(async () => { await current.refreshSettings(); });
    expect(scopeGets()).toHaveLength(1);
  });

  it('takes the saved merged view from the broadcast instead of reading it again', async () => {
    render(<><Consumer /><ScopeConsumer /></>, { wrapper: Wrapper });
    await waitFor(() => expect(scopeGets()).toHaveLength(1));
    await waitFor(() => expect(mergedGets()).toHaveLength(1));

    await act(async () => { await current.updateSetting(SettingKey.FONT_SIZE, 15); });

    await waitFor(() => expect(current.settings[SettingKey.FONT_SIZE]).toBe(15));
    // The scope the rows show is read again, since the broadcast carries only the merged view.
    await waitFor(() => expect(scopeGets()).toHaveLength(2));
    expect(mergedGets()).toHaveLength(1);
  });
});
