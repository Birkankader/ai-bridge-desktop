import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
const project = vi.hoisted(() => ({ dir: '/repo' as string | null, folderless: false }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => (project.dir ? { workingDirectory: project.dir } : null),
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettingsOrNull: () => ({ chatWithoutFolder: project.folderless }) }));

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
  project.folderless = false;
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockResolvedValue(report);
});

/** The tab that reads every project's chats. */
const allProjects = () => screen.getByRole('tab', { name: 'All projects' });

describe('the token usage panel', () => {
  it('reads this project as soon as it opens, in the local day, and shows tokens per day and per chat', async () => {
    render(<NativeUsagePanel />);
    expect(screen.getByRole('tab', { name: 'This project: repo' })).toHaveAttribute('aria-selected', 'true');
    expect(bridge.send.mock.calls).toEqual([[MessageType.GET_NATIVE_USAGE, {
      workingDir: '/repo',
      utcOffsetMinutes: -new Date().getTimezoneOffset(),
    }]]);
    const row = (await screen.findByText('2026-11-02')).closest('tr')!;
    expect(within(row).getByText((1000).toLocaleString())).toBeInTheDocument();
    expect(within(row).getByText('250')).toBeInTheDocument();
    expect(within(row).getByText('25%')).toBeInTheDocument();
    expect(screen.getByText('Fix the parser')).toBeInTheDocument();
  });

  it('reads every project only when they are chosen, not when the focus passes over them', async () => {
    render(<NativeUsagePanel />);
    await screen.findByText('2026-11-02');
    fireEvent.keyDown(screen.getByRole('tab', { name: 'This project: repo' }), { key: 'ArrowRight' });
    expect(bridge.send).toHaveBeenCalledTimes(1);
    fireEvent.click(allProjects());
    expect(allProjects()).toHaveAttribute('aria-selected', 'true');
    expect(bridge.send).toHaveBeenCalledTimes(2);
    expect(bridge.send.mock.calls[1][1]).not.toHaveProperty('workingDir');
    expect(await screen.findByText('2026-11-02')).toBeInTheDocument();
  });

  it('shows no number of the project as one of all projects while those are read', async () => {
    render(<NativeUsagePanel />);
    await screen.findByText('2026-11-02');
    let finish: (value: unknown) => void = () => {};
    bridge.send.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    fireEvent.click(allProjects());
    expect(screen.queryByRole('table')).toBeNull();
    expect(screen.getByRole('status')).toHaveTextContent('Reading');
    await act(async () => { finish(report); });
    expect(screen.getAllByRole('table')).toHaveLength(3);
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('takes the folder of the chats without a project for no project', async () => {
    const view = render(<NativeUsagePanel />);
    await screen.findByText('2026-11-02');
    project.folderless = true;
    view.rerender(<NativeUsagePanel />);
    expect(screen.queryByRole('tab')).toBeNull();
    expect(screen.queryByText('2026-11-02')).toBeNull();
    expect(screen.getByRole('button', { name: 'Read all projects' })).toBeEnabled();
    expect(bridge.send).toHaveBeenCalledTimes(1);
  });

  it('does not let a slow read of all projects cover the project chosen after it', async () => {
    render(<NativeUsagePanel />);
    await screen.findByText('2026-11-02');
    let finish: (value: unknown) => void = () => {};
    bridge.send.mockReturnValueOnce(new Promise((resolve) => { finish = resolve; }));
    fireEvent.click(allProjects());
    fireEvent.click(screen.getByRole('tab', { name: 'This project: repo' }));
    expect(await screen.findByText('2026-11-02')).toBeInTheDocument();
    await act(async () => { finish({ ...report, days: [{ ...totals, day: '2020-01-01' }] }); });
    expect(screen.queryByText('2020-01-01')).toBeNull();
    expect(screen.getByText('2026-11-02')).toBeInTheDocument();
  });

  it('says the provider did not report the cache rather than showing 0%, and marks a child chat', async () => {
    render(<NativeUsagePanel />);
    const child = (await screen.findByText(/chat-2/)).closest('tr')!;
    expect(child).toHaveTextContent('Subtask:');
    expect(within(child).getByText('Not reported')).toBeInTheDocument();
  });

  it('reads nothing until asked when no project is open, and names what it left out', async () => {
    project.dir = null;
    bridge.send.mockResolvedValue({ ...report, truncated: true, chatsOmitted: 4, daysOmitted: 0 });
    render(<NativeUsagePanel />);
    expect(screen.queryByRole('tab')).toBeNull();
    expect(bridge.send).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Read all projects' }));
    expect(bridge.send.mock.calls[0][1]).not.toHaveProperty('workingDir');
    expect(await screen.findByText(/stopped before the end/)).toBeInTheDocument();
    expect(screen.getByText(/4 more/)).toBeInTheDocument();
  });

  it('shows an empty report and a failed read as what they are, and reads again when asked', async () => {
    bridge.send.mockResolvedValueOnce({ ...report, chats: [], days: [] });
    render(<NativeUsagePanel />);
    expect(await screen.findByText(/No usage/)).toBeInTheDocument();
    bridge.send.mockRejectedValueOnce(new Error('cannot read'));
    fireEvent.click(allProjects());
    expect(await screen.findByRole('alert')).toHaveTextContent('cannot read');
    expect(screen.queryByText(/No usage/)).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('2026-11-02')).toBeInTheDocument();
    expect(bridge.send.mock.calls[2][1]).not.toHaveProperty('workingDir');
  });
});
