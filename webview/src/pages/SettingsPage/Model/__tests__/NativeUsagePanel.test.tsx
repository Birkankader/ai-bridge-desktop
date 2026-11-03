import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
const project = vi.hoisted(() => ({ dir: '/repo' as string | null }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => (project.dir ? { workingDirectory: project.dir } : null),
}));

import { NativeUsagePanel } from '../NativeUsagePanel';

const totals = { requests: 2, promptTokens: 1000, cachedPromptTokens: 250, completionTokens: 50, cacheReported: 2 };
const silent = { requests: 1, promptTokens: 300, cachedPromptTokens: 0, completionTokens: 20, cacheReported: 0 };

const report = {
  status: 'ok',
  totals: { ...totals, requests: 3 },
  chats: [
    { ...totals, sessionId: 'chat-1', title: 'Fix the parser', parentSessionId: null },
    { ...silent, sessionId: 'chat-2', title: null, parentSessionId: 'chat-1' },
  ],
  days: [{ ...totals, day: '2026-11-02' }, { ...silent, day: '2026-11-01' }],
  truncated: false,
  chatsOmitted: 0,
  daysOmitted: 0,
  scannedFiles: 2,
};

beforeEach(() => {
  project.dir = '/repo';
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockResolvedValue(report);
});

describe('the token usage panel', () => {
  it('reads nothing until asked, since the journals can be large', () => {
    render(<NativeUsagePanel />);
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('asks for this project in the local day, and shows tokens per day and per chat', async () => {
    render(<NativeUsagePanel />);
    fireEvent.click(screen.getByRole('button', { name: 'This project' }));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_USAGE, {
      workingDir: '/repo',
      utcOffsetMinutes: -new Date().getTimezoneOffset(),
    });
    const row = (await screen.findByText('2026-11-02')).closest('tr')!;
    expect(within(row).getByText((1000).toLocaleString())).toBeInTheDocument();
    expect(within(row).getByText('250')).toBeInTheDocument();
    expect(within(row).getByText('25%')).toBeInTheDocument();
    expect(screen.getByText('Fix the parser')).toBeInTheDocument();
  });

  it('says the provider did not report the cache rather than showing 0%, and marks a child chat', async () => {
    render(<NativeUsagePanel />);
    fireEvent.click(screen.getByRole('button', { name: 'All projects' }));
    const child = (await screen.findByText(/chat-2/)).closest('tr')!;
    expect(child).toHaveTextContent('Child');
    expect(within(child).getByText('Not reported')).toBeInTheDocument();
    expect(bridge.send.mock.calls[0][1]).not.toHaveProperty('workingDir');
  });

  it('offers only all projects when no project is open, and names what it left out', async () => {
    project.dir = null;
    bridge.send.mockResolvedValue({ ...report, truncated: true, chatsOmitted: 4, daysOmitted: 0 });
    render(<NativeUsagePanel />);
    expect(screen.queryByRole('button', { name: 'This project' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'All projects' }));
    expect(await screen.findByText(/stopped before the end/)).toBeInTheDocument();
    expect(screen.getByText(/4 more/)).toBeInTheDocument();
  });

  it('shows an empty report and a failed read as what they are', async () => {
    bridge.send.mockResolvedValueOnce({ ...report, chats: [], days: [] });
    render(<NativeUsagePanel />);
    fireEvent.click(screen.getByRole('button', { name: 'All projects' }));
    expect(await screen.findByText(/No usage/)).toBeInTheDocument();
    bridge.send.mockRejectedValueOnce(new Error('cannot read'));
    fireEvent.click(screen.getByRole('button', { name: 'All projects' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('cannot read');
  });
});
