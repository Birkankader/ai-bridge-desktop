import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { Route } from '@/router/routes';
import { OPEN_SETTINGS_EVENT, type OpenSettingsDetail } from '@/utils/openSettingsAt';

const bridge = vi.hoisted(() => ({ send: vi.fn() }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => ({ send: bridge.send, isConnected: true }) }));

import { cacheShare, NativeMonitorPanel } from '../NativeMonitorPanel';

const view = {
  status: 'ok',
  at: '2026-11-03T10:00:00.000Z',
  running: 1,
  chatCount: 3,
  scanning: false,
  queue: { limit: 4, active: 1, queued: 0 },
  chats: [
    {
      sessionId: 'c1',
      title: 'Fix the header',
      running: true,
      turns: 7,
      retries: 2,
      recoveries: 1,
      waiting: true,
      wait: { retryAt: Date.parse('2026-11-03T10:01:00.000Z'), attempt: 1, kind: 'rate', message: 'busy' },
      promptTokens: 1000,
      cachedPromptTokens: 250,
      cacheReported: 1,
      journal: { bytes: 2048, scanning: false, unreadable: false },
    },
    {
      sessionId: 'c2',
      title: 'Silent provider',
      running: false,
      turns: 1,
      lastTurnStatus: 'failed',
      retries: 0,
      recoveries: 0,
      waiting: false,
      promptTokens: 10,
      cachedPromptTokens: 0,
      cacheReported: 0,
      journal: { bytes: 10, scanning: false, unreadable: true },
    },
  ],
  errors: [{ sessionId: 'c2', title: 'Silent provider', message: 'Provider said no', at: '2026-11-03T09:00:00.000Z' }],
  mcp: { servers: [{ id: 's', name: 'docs', enabled: true, status: 'ready', tools: 3 }] },
  processes: [{ sessionId: 'c1', processId: 'p', command: 'npm run dev', running: true, bytes: 12 }],
};

const polls = () => bridge.send.mock.calls.filter(([type]) => type === MessageType.GET_NATIVE_MONITOR);

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  bridge.send.mockReset();
  bridge.send.mockResolvedValue(view);
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('the monitor', () => {
  it('shows what the core answered and changes nothing', async () => {
    render(<NativeMonitorPanel />);
    expect(await screen.findByText('Fix the header')).toBeInTheDocument();
    expect(screen.getByText('25%')).toBeInTheDocument();
    expect(screen.getByText('Provider said no')).toBeInTheDocument();
    expect(screen.getByText('npm run dev')).toBeInTheDocument();
    expect(screen.getByText(/docs/)).toBeInTheDocument();
    // The one button leads to a setting; nothing here changes what runs.
    expect(screen.getAllByRole('button').map(button => button.textContent)).toEqual(['Change the limit']);
    expect(new Set(bridge.send.mock.calls.map(([type]) => type))).toEqual(new Set([MessageType.GET_NATIVE_MONITOR]));
  });

  it('says how many chats work at once and leads to the limit', async () => {
    const opened: OpenSettingsDetail[] = [];
    const listen = (event: Event) => { opened.push((event as CustomEvent<OpenSettingsDetail>).detail); };
    window.addEventListener(OPEN_SETTINGS_EVENT, listen);
    render(<NativeMonitorPanel />);
    expect(await screen.findByText('Working at once: 1 / 4 · waiting: 0')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Change the limit' }));
    window.removeEventListener(OPEN_SETTINGS_EVENT, listen);
    expect(opened).toEqual([{ route: Route.SETTINGS_CHAT, settingId: 'concurrent-chats' }]);
  });

  it('says how a turn ended and what a goal is doing in words, and nothing about a turn that ended as asked', async () => {
    const idle = { ...view.chats[1], journal: view.chats[0].journal };
    bridge.send.mockResolvedValue({ ...view, chats: [
      { ...idle, sessionId: 'a', title: 'Done', lastTurnStatus: 'completed' },
      { ...idle, sessionId: 'b', title: 'Broken', goal: { status: 'paused', turnsUsed: 3 } },
      { ...idle, sessionId: 'c', title: 'Newer', lastTurnStatus: 'some_new_end' },
    ] });
    render(<NativeMonitorPanel />);
    const stateOf = async (title: string) => (await screen.findByText(title)).closest('tr')!.children[1].textContent;
    expect(await stateOf('Done')).toBe('Idle');
    expect(await stateOf('Broken')).toBe('Idle · Failed · Goal paused, turns: 3');
    expect(await stateOf('Newer')).toBe('Idle · some_new_end');
  });

  it('asks again while on screen, and not behind another window or once gone', async () => {
    const { unmount } = render(<NativeMonitorPanel />);
    await screen.findByText('Fix the header');
    expect(polls()).toHaveLength(1);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3000);
    });
    expect(polls()).toHaveLength(2);

    const hidden = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(9000);
    });
    expect(polls()).toHaveLength(2);
    hidden.mockRestore();

    unmount();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(9000);
    });
    expect(polls()).toHaveLength(2);
  });

  it('says so when it cannot read, and recovers', async () => {
    bridge.send.mockRejectedValueOnce(new Error('no answer'));
    render(<NativeMonitorPanel />);
    expect(await screen.findByRole('alert')).toHaveTextContent('no answer');
    await act(async () => {
      await vi.advanceTimersByTimeAsync(3000);
    });
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('does not call a provider that said nothing a cache of zero', () => {
    expect(cacheShare({ promptTokens: 10, cachedPromptTokens: 0, cacheReported: 0 }, 'not reported')).toBe('not reported');
    expect(cacheShare({ promptTokens: 10, cachedPromptTokens: 0, cacheReported: 1 }, 'not reported')).toBe('0%');
  });
});
