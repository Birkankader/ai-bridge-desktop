import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MessageType, type NativeTeamTemplate } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { TeamTemplatesPanel } from '../TeamTemplatesPanel';

const template: NativeTeamTemplate = {
  id: 't1', name: 'New team', description: '', agents: ['postgis', 'gone'], maxParallel: 2,
  plan: { goal: 'Index', steps: [{ id: 'a', title: 'A', prompt: 'Do', context: '', scope: [], read_only: false, depends_on: [], base: 'source', locked: false }] },
  createdAt: '2026-11-04T00:00:00Z', updatedAt: '2026-11-04T00:00:00Z',
};

const agents = {
  folder: '', notice: null, agents: [
    { name: 'postgis', description: '', enabled: true, problem: null, readOnly: false, tools: null },
    { name: 'crs-reviewer', description: '', enabled: true, problem: null, readOnly: true, tools: null },
    { name: 'off', description: '', enabled: false, problem: null, readOnly: false, tools: null },
  ],
};

beforeEach(() => {
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_TEAM_TEMPLATES) return { templates: [template] };
    if (type === MessageType.GET_NATIVE_AGENTS) return agents;
    if (type === MessageType.UPDATE_NATIVE_TEAM_TEMPLATE || type === MessageType.CREATE_NATIVE_TEAM_TEMPLATE) {
      const saved = { ...template, ...payload, updatedAt: 'later' } as NativeTeamTemplate;
      return { template: saved, templates: [saved] };
    }
    if (type === MessageType.DELETE_NATIVE_TEAM_TEMPLATE) return { templates: [] };
    throw new Error(`unexpected ${type}`);
  });
});

const row = () => document.querySelector('[data-team-template="t1"]') as HTMLElement;

describe('TeamTemplatesPanel', () => {
  it('saves each change as it is made: a name when it is left, an agent and the number at once right away', async () => {
    render(<TeamTemplatesPanel />);
    const name = await screen.findByDisplayValue('New team');
    // Only enabled agents are offered, and one the template names that is gone stays to be taken out.
    expect(within(row()).getByRole('checkbox', { name: /crs-reviewer/ })).not.toBeChecked();
    expect(within(row()).queryByRole('checkbox', { name: /^off/ })).not.toBeInTheDocument();
    expect(within(row()).getByRole('checkbox', { name: /gone/ })).toBeChecked();
    expect(within(row()).getByText('Steps in the plan skeleton: 1')).toBeInTheDocument();
    fireEvent.change(name, { target: { value: 'GIS review' } });
    fireEvent.blur(name);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.objectContaining({ id: 't1', name: 'GIS review' })));
    fireEvent.click(within(row()).getByRole('checkbox', { name: /gone/ }));
    await waitFor(() => expect(bridge.send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.objectContaining({ agents: ['postgis'] })));
    fireEvent.change(within(row()).getByRole('combobox'), { target: { value: '' } });
    await waitFor(() => expect(bridge.send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.objectContaining({ maxParallel: undefined })));
    fireEvent.click(within(row()).getByRole('button', { name: 'Remove the plan skeleton' }));
    await waitFor(() => expect(bridge.send).toHaveBeenLastCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.objectContaining({ plan: undefined })));
  });

  it('adds a template under a free name and deletes one', async () => {
    render(<TeamTemplatesPanel />);
    await screen.findByDisplayValue('New team');
    fireEvent.click(screen.getByRole('button', { name: 'Add a team template' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, { name: 'New team 2', agents: [] }));
    await waitFor(() => expect(within(row()).getByRole('button', { name: 'Delete' })).toBeEnabled());
    fireEvent.click(within(row()).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_TEAM_TEMPLATE, { id: 't1' }));
    expect(await screen.findByText('No team templates yet.')).toBeInTheDocument();
  });

  it('shows a refused save, and why a file offers nothing', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_TEAM_TEMPLATES) return { templates: [template] };
      if (type === MessageType.GET_NATIVE_AGENTS) return agents;
      throw new Error('The agent "gone" is not one of the enabled agents.');
    });
    const { unmount } = render(<TeamTemplatesPanel />);
    fireEvent.click(await screen.findByRole('checkbox', { name: /crs-reviewer/ }));
    expect(await screen.findByRole('alert')).toHaveTextContent('not one of the enabled agents');
    unmount();
    bridge.send.mockImplementation(async (type: string) => (type === MessageType.GET_NATIVE_AGENTS
      ? agents : { templates: [], notice: 'The team templates are not valid, so none are offered.' }));
    render(<TeamTemplatesPanel />);
    expect(await screen.findByRole('status')).toHaveTextContent('not valid');
    expect(screen.getByText('No team templates yet.')).toBeInTheDocument();
  });
});
