import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

const openTeams = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openTeams', () => ({ openTeams }));

import { CommandsPanel } from '../CommandsPanel';
import { SkillsPanel } from '../SkillsPanel';
import { AgentsPanel } from '../AgentsPanel';

const list = {
  folder: 'C:\\Users\\someone\\.ai-bridge\\commands',
  commands: [
    { name: 'review', description: 'Review the staged diff', body: 'Review $ARGUMENTS', problem: null },
    { name: 'big', description: '', body: '', problem: 'too_large' },
  ],
};

beforeEach(() => {
  bridge.isConnected = true;
  openTeams.mockReset();
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_NATIVE_COMMANDS) return list;
    if (type === MessageType.OPEN_NATIVE_COMMANDS_FOLDER) return { status: 'ok', folder: list.folder };
    throw new Error(`unexpected ${type}`);
  });
});

describe('the user content settings', () => {
  it('lists the commands with the reason a broken one cannot run, and opens the folder', async () => {
    render(<CommandsPanel />);
    expect(await screen.findByText('/review')).toBeInTheDocument();
    expect(screen.getByText('Review the staged diff')).toBeInTheDocument();
    expect(screen.getByText('/big')).toBeInTheDocument();
    expect(screen.getByText('The file is larger than 32 KiB')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Open folder' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.OPEN_NATIVE_COMMANDS_FOLDER, {}));
  });

  it('says so when there are no commands yet', async () => {
    bridge.send.mockImplementation(async () => ({ folder: list.folder, commands: [] }));
    render(<CommandsPanel />);
    expect(await screen.findByText(/No commands yet/)).toBeInTheDocument();
  });

  // The lists, their switches and their reasons live on the Agents and Skills tabs now
  // (pages/TeamsPage/__tests__/AgentsTab.test.tsx and SkillsTab.test.tsx): settings keep one
  // sentence and the way there, so there is one editor and not two.
  it('sends the agents to the Agents tab, asking the core for nothing', () => {
    render(<AgentsPanel />);
    expect(screen.getByText('Agents')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Open Agents' }));
    expect(openTeams).toHaveBeenCalledWith({ tab: 'agents' });
    expect(bridge.send).not.toHaveBeenCalled();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('sends the skills to the Skills tab, asking the core for nothing', () => {
    render(<SkillsPanel />);
    expect(screen.getByText('Skills')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Open Skills' }));
    expect(openTeams).toHaveBeenCalledWith({ tab: 'skills' });
    expect(bridge.send).not.toHaveBeenCalled();
    expect(screen.queryByRole('switch')).toBeNull();
  });

  it('requests nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<CommandsPanel />);
    expect(bridge.send).not.toHaveBeenCalled();
  });
});
