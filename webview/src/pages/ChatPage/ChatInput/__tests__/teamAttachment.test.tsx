import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { AttachmentType, TeamAttachment, attachmentFromPayload } from '@/types';

const mocks = vi.hoisted(() => ({
  send: vi.fn(), openTeams: vi.fn(),
  /** What the window's own list of teams answers, and its push. */
  teams: { list: [] as unknown[], changed: () => {} },
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: mocks.send }) }));
vi.mock('@/utils/openTeams', () => ({ openTeams: mocks.openTeams }));
vi.mock('@/api/bridge/Bridge', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/api/bridge/Bridge')>()),
  getBridge: () => ({
    isConnected: true,
    request: async (type: string) => (type === MessageType.GET_NATIVE_TEAM_TEMPLATES ? { templates: mocks.teams.list } : { agents: [] }),
    subscribe: (type: string, handler: () => void) => {
      if (type === MessageType.NATIVE_TEAM_TEMPLATES_UPDATED) mocks.teams.changed = handler;
      return () => {};
    },
    onConnectionChange: () => () => {},
  }),
}));

import { resetIdentityStores } from '@/components/Identity';
import { AttachMenu } from '../AttachMenu';
import { TeamHint, TeamPicker } from '../TeamPicker';

const step = (id: string, title: string, agent?: string) => ({
  id, title, agent, prompt: 'p', context: '', scope: [] as string[], read_only: false, depends_on: [] as string[], base: 'source', locked: false,
});
const gis = {
  id: 't1', name: 'GIS review', description: 'Review the map', agents: ['postgis', 'crs-reviewer'], createdAt: null, updatedAt: null,
  plan: { goal: 'Review', steps: [step('a', 'Check the CRS', 'crs-reviewer'), step('b', 'Index it')] },
};
const lone = { id: 't2', name: 'Docs sweep', description: '', agents: [], createdAt: null, updatedAt: null };

let notice: string | undefined;

beforeEach(() => {
  resetIdentityStores();
  mocks.teams.list = [gis, lone];
  notice = undefined;
  mocks.send.mockImplementation(async () => ({ templates: [gis, lone], notice }));
});

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

function renderPicker(team?: TeamAttachment) {
  const onPick = vi.fn();
  const onClear = vi.fn();
  const onClosed = vi.fn();
  render(<TeamPicker team={team} onPick={onPick} onClear={onClear} onClosed={onClosed} />);
  return { onPick, onClear, onClosed };
}
const button = () => document.querySelector('[data-team-picker] button[aria-haspopup]') as HTMLButtonElement;
const arrives = () => waitFor(() => expect(button()).not.toBeNull());
const open = async () => {
  await arrives();
  fireEvent.click(button());
  await screen.findByRole('option', { name: /GIS review/ });
};
const box = () => screen.getByRole('combobox');

describe('the team picker', () => {
  it('has no button until there is a team, and follows the teams as they change', async () => {
    mocks.teams.list = [];
    renderPicker();
    await act(async () => {});
    expect(button()).toBeNull();
    mocks.teams.list = [lone];
    await act(async () => mocks.teams.changed());
    expect(button()).toHaveTextContent('Team');
    mocks.teams.list = [];
    await act(async () => mocks.teams.changed());
    expect(button()).toBeNull();
  });

  it('keeps the button of a picked team that is gone, so the pick can be taken back', async () => {
    mocks.teams.list = [];
    mocks.send.mockImplementation(async () => ({ templates: [] }));
    const { onClear } = renderPicker(new TeamAttachment({ templateId: 'gone', name: 'Old team' }));
    await act(async () => {});
    expect(button()).toHaveTextContent('Old team');
    fireEvent.click(button());
    expect(await screen.findByText('No teams yet. Make one on the Teams tab of Subagents & skills.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('option', { name: 'No team' }));
    expect(onClear).toHaveBeenCalledTimes(1);
  });

  it('reads the teams again when it opens, and lists them with one line each', async () => {
    renderPicker();
    await arrives();
    expect(mocks.send).not.toHaveBeenCalled();
    expect(button()).toHaveTextContent('Team');
    await open();
    expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TEAM_TEMPLATES, {});
    expect(screen.getAllByRole('option').map(row => row.textContent)).toEqual([
      'No team',
      'GIS reviewpostgis, crs-reviewer · 2 steps',
      'Docs sweepGeneral subagent only · No steps',
    ]);
  });

  it('picks a team with a click, and shows the picked team on the button with its full name in the label', async () => {
    const { onPick } = renderPicker();
    await open();
    fireEvent.click(screen.getByRole('option', { name: /GIS review/ }));
    expect(onPick).toHaveBeenCalledWith('t1', 'GIS review');
    expect(screen.queryByRole('listbox')).toBeNull();
    cleanup();
    renderPicker(new TeamAttachment({ templateId: 't1', name: 'GIS review' }));
    expect(button()).toHaveTextContent('GIS review');
    expect(button()).toHaveAttribute('aria-label', 'Team: GIS review. Change or remove.');
    // The picked team's round mark is on the button, decoration beside its name.
    expect(button().querySelector('[data-identity-mark="team"]')).toHaveAttribute('aria-hidden', 'true');
  });

  it('clears the team with No team, and marks the picked one as selected', async () => {
    const { onClear } = renderPicker(new TeamAttachment({ templateId: 't1', name: 'GIS review' }));
    fireEvent.click(button());
    await screen.findByRole('option', { name: /GIS review/ });
    expect(screen.getByRole('option', { name: /GIS review/ })).toHaveAttribute('aria-selected', 'true');
    fireEvent.click(screen.getByRole('option', { name: 'No team' }));
    expect(onClear).toHaveBeenCalledTimes(1);
  });

  it('is driven from the keyboard: arrows, Enter, and Escape that returns focus to the button', async () => {
    const { onPick, onClosed } = renderPicker();
    await open();
    expect(box()).toHaveFocus();
    expect(onClosed).not.toHaveBeenCalled();
    expect(box()).toHaveAttribute('aria-activedescendant', expect.stringMatching(/-none$/));
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    expect(screen.getByRole('option', { name: /GIS review/ })).toHaveAttribute('id', box().getAttribute('aria-activedescendant'));
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    // Wraps round to "No team".
    expect(box()).toHaveAttribute('aria-activedescendant', expect.stringMatching(/-none$/));
    fireEvent.keyDown(box(), { key: 'ArrowUp' });
    fireEvent.keyDown(box(), { key: 'Enter' });
    expect(onPick).toHaveBeenCalledWith('t2', 'Docs sweep');
    expect(button()).toHaveFocus();
    // The composer hears of it, for a card that waits for the keyboard.
    expect(onClosed).toHaveBeenCalledTimes(1);

    fireEvent.click(button());
    await screen.findByRole('listbox');
    fireEvent.keyDown(box(), { key: 'Escape' });
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(button()).toHaveFocus();
    expect(onClosed).toHaveBeenCalledTimes(2);
  });

  it('filters by typing, on the name, the description and the agents', async () => {
    const { onPick } = renderPicker();
    await open();
    fireEvent.change(box(), { target: { value: 'crs-rev' } });
    expect(screen.getAllByRole('option').map(row => row.textContent?.split(/(?=postgis)/)[0])).toEqual(['No team', 'GIS review']);
    fireEvent.change(box(), { target: { value: 'map' } });
    expect(screen.getByRole('option', { name: /GIS review/ })).toBeInTheDocument();
    fireEvent.change(box(), { target: { value: 'GİS REVİEW' } });
    expect(screen.getByRole('option', { name: /GIS review/ })).toBeInTheDocument();
    fireEvent.change(box(), { target: { value: 'zzz' } });
    expect(screen.getByText('No team matches.')).toBeInTheDocument();
    fireEvent.change(box(), { target: { value: 'docs' } });
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    fireEvent.keyDown(box(), { key: 'Enter' });
    expect(onPick).toHaveBeenCalledWith('t2', 'Docs sweep');
  });

  it('previews the steps of the focused team, titles and agents', async () => {
    renderPicker();
    await open();
    // The region is there before any team is focused, so the rows never move when one is.
    const preview = document.querySelector('[data-team-preview]') as HTMLElement;
    expect(preview).not.toBeNull();
    expect(preview.textContent).toBe('');
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    expect(document.querySelector('[data-team-preview]')).toBe(preview);
    expect(preview).toHaveTextContent('Steps of GIS review');
    expect(preview.querySelectorAll('li')).toHaveLength(2);
    expect(preview.querySelectorAll('li')[0]).toHaveTextContent('Check the CRS · crs-reviewer');
    expect(preview.querySelectorAll('li')[1]).toHaveTextContent('Index it · general subagent');
    // An agent's name is in the UI font, like every other name in the app; it reads left to right.
    expect(preview.querySelectorAll('li')[0].querySelector('[dir="ltr"]')).toHaveTextContent('crs-reviewer');
    expect(preview.querySelectorAll('li')[0].querySelector('.font-mono')).toBeNull();
    expect(preview.querySelectorAll('li')[1].querySelector('[dir="ltr"]')).toBeNull();
    // Each step shows its agent's mark, the general agent its own.
    expect(preview.querySelectorAll('li')[0].querySelector('[data-identity-mark="agent"]')).not.toBeNull();
    expect(preview.querySelectorAll('li')[1].querySelector('[data-identity-mark="general"]')).not.toBeNull();
    fireEvent.keyDown(box(), { key: 'ArrowDown' });
    expect(preview).toHaveTextContent('This team has no steps.');
  });

  it('shows the file notice, and opens the Teams page from Manage teams', async () => {
    notice = 'The teams file could not be read.';
    mocks.send.mockImplementation(async () => ({ templates: [], notice }));
    renderPicker();
    await arrives();
    fireEvent.click(button());
    expect(await screen.findByText('The teams file could not be read.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Manage teams…' }));
    expect(mocks.openTeams).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(screen.queryByRole('listbox')).toBeNull());
  });

  it('shows the error when the teams cannot be read', async () => {
    mocks.send.mockRejectedValue(new Error('no core'));
    renderPicker();
    await arrives();
    fireEvent.click(button());
    expect(await screen.findByText('no core')).toBeInTheDocument();
  });
});

describe('a team on a message', () => {
  it('is not offered in the attach menu any more', () => {
    render(
      <AttachMenu addImageAttachment={vi.fn()} addFileAttachment={vi.fn()} addFolderAttachment={vi.fn()} isOpen onClose={vi.fn()} />,
    );
    expect(screen.queryByText('Team')).not.toBeInTheDocument();
    expect(mocks.send).not.toHaveBeenCalled();
  });

  it('sends only the id and the name, and comes back with a message handed back for a new chat', () => {
    const team = new TeamAttachment({ templateId: 't1', name: 'GIS review' });
    expect({ ...team.toPayload() }).toEqual({ type: AttachmentType.Team, id: 't1', name: 'GIS review' });
    const back = attachmentFromPayload({ type: 'team', id: 't1', name: 'GIS review' });
    expect(back).toBeInstanceOf(TeamAttachment);
    expect((back as TeamAttachment).templateId).toBe('t1');
  });
});

describe('the line under the composer', () => {
  it('says what a picked team will do', async () => {
    render(<TeamHint team={new TeamAttachment({ templateId: 't1', name: 'GIS review' })} />);
    expect(await screen.findByText("The lead agent will propose a plan from GIS review's steps for you to approve.")).toBeInTheDocument();
  });

  it('is hidden for a team that no longer exists', async () => {
    render(<TeamHint team={new TeamAttachment({ templateId: 'gone', name: 'Old team' })} />);
    await waitFor(() => expect(mocks.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_TEAM_TEMPLATES, {}));
    await act(async () => {});
    expect(document.querySelector('[data-team-hint]')).toBeNull();
  });
});
