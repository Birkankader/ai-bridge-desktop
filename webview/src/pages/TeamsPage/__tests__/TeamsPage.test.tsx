import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { MessageType, type NativeTaskPlan, type NativeTeamTemplate } from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(() => () => {}), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
const starting = vi.hoisted(() => ({ block: null as null | 'noProject' | 'notBuiltIn', start: vi.fn() }));
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => starting }));
const settingsLink = vi.hoisted(() => vi.fn());
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: settingsLink }));

import { TeamsPage } from '../TeamsPage';
import { chooseValue, offeredOptions } from '@/components/Select/__tests__/choose';

const step = (id: string, patch: Partial<NativeTaskPlan['steps'][number]> = {}) => ({
  id, title: `Step ${id}`, prompt: `Do ${id}`, context: '', scope: [] as string[], read_only: false,
  depends_on: [] as string[], base: 'source', locked: false, ...patch,
});

const team = (patch: Partial<NativeTeamTemplate> = {}): NativeTeamTemplate => ({
  id: 't1', name: 'Index', description: 'Builds the spatial index', agents: ['postgis', 'gone'], maxParallel: 2,
  plan: { goal: 'Index the layers', steps: [step('a'), step('b')] },
  createdAt: '2026-11-04T00:00:00Z', updatedAt: '2026-11-04T00:00:00Z', ...patch,
});

const agents = {
  folder: '', notice: null, agents: [
    { name: 'postgis', description: 'Writes SQL', enabled: true, problem: null, readOnly: false, tools: null },
    { name: 'crs-reviewer', description: 'Reviews', enabled: true, problem: null, readOnly: true, tools: null },
    { name: 'off', description: '', enabled: false, problem: null, readOnly: false, tools: null },
  ],
};

let store: NativeTeamTemplate[] = [];
let notice: string | undefined;
let refuse: string | undefined;
let nextId = 1;
/** What the core does to a team it saves (it trims, reorders keys, forces read-only), and a gate to hold a save. */
let normalise: ((saved: NativeTeamTemplate) => NativeTeamTemplate) | undefined;
let hold: Promise<void> | undefined;

beforeEach(() => {
  starting.block = null;
  starting.start.mockReset();
  settingsLink.mockReset();
  store = [team()];
  notice = undefined;
  refuse = undefined;
  nextId = 1;
  normalise = undefined;
  hold = undefined;
  bridge.subscribe.mockImplementation(() => () => {});
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown>) => {
    if (type === MessageType.GET_NATIVE_TEAM_TEMPLATES) return { templates: store, notice };
    if (type === MessageType.GET_NATIVE_AGENTS) return agents;
    if (type === MessageType.CREATE_NATIVE_TEAM_TEMPLATE) {
      const created = { ...team(), ...payload, id: `new-${nextId++}`, updatedAt: 'now' } as NativeTeamTemplate;
      if (payload.plan === undefined) delete created.plan;
      store = [...store, created];
      return { template: created, templates: store };
    }
    if (type === MessageType.UPDATE_NATIVE_TEAM_TEMPLATE) {
      const gate = hold;
      hold = undefined;
      if (gate) await gate;
      if (refuse) throw new Error(refuse);
      let saved: NativeTeamTemplate = { ...(payload as unknown as NativeTeamTemplate), updatedAt: `later-${nextId++}` };
      if (normalise) saved = normalise(saved);
      store = store.map(item => (item.id === saved.id ? saved : item));
      return { template: saved, templates: store };
    }
    if (type === MessageType.DELETE_NATIVE_TEAM_TEMPLATE) {
      store = store.filter(item => item.id !== payload.id);
      return { templates: store };
    }
    throw new Error(`unexpected ${type}`);
  });
});

afterEach(cleanup);

function Where() {
  return <p data-testid="where">{useLocation().pathname}</p>;
}

function renderPage(path = '/teams') {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Where />
      <Routes>
        <Route path="/teams/*" element={<TeamsPage />} />
      </Routes>
    </MemoryRouter>,
  );
}

const where = () => screen.getByTestId('where').textContent;
const lastUpdate = () => {
  const calls = bridge.send.mock.calls.filter(call => call[0] === MessageType.UPDATE_NATIVE_TEAM_TEMPLATE);
  return calls[calls.length - 1]?.[1] as NativeTeamTemplate;
};
const editor = () => document.querySelector('[data-team-editor]') as HTMLElement;
const stepOf = (id: string) => document.querySelector(`[data-plan-step="${id}"]`) as HTMLElement;
const order = () => Array.from(document.querySelectorAll('[data-plan-step]')).map(node => node.getAttribute('data-plan-step'));

describe('the list', () => {
  it('shows each team as a card: name, description, agents (one that is off struck through), steps and tasks at once', async () => {
    renderPage();
    const card = await screen.findByRole('heading', { level: 2, name: 'Index' }).then(heading => heading.closest('li') as HTMLElement);
    expect(within(card).getByText('Builds the spatial index')).toBeInTheDocument();
    const gone = within(card).getByText('gone');
    expect(gone).toHaveClass('line-through');
    expect(within(card).getByText('off')).toBeInTheDocument();
    expect(within(card).getByText('postgis')).not.toHaveClass('line-through');
    expect(within(card).getByText(/2 steps/)).toBeInTheDocument();
    expect(within(card).getByText(/up to 2 at once/)).toBeInTheDocument();
    expect(within(card).getByRole('button', { name: 'Start a chat' })).toBeEnabled();
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Teams');
  });

  it('hands the team over when Start a chat is pressed', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Start a chat' }));
    expect(starting.start).toHaveBeenCalledWith(expect.objectContaining({ id: 't1', name: 'Index' }));
  });

  it('turns Start a chat off with the reason beside it when no project is open', async () => {
    starting.block = 'noProject';
    renderPage();
    const button = await screen.findByRole('button', { name: 'Start a chat' });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('title', 'Open a project first.');
    expect(document.querySelector('[data-start-reason]')).toHaveTextContent('Open a project first.');
    fireEvent.click(button);
    expect(starting.start).not.toHaveBeenCalled();
  });

  it('says built-in chats are needed, and links to the model settings', async () => {
    starting.block = 'notBuiltIn';
    renderPage();
    const button = await screen.findByRole('button', { name: 'Start a chat' });
    expect(button).toBeDisabled();
    expect(document.querySelector('[data-start-reason]')).toHaveTextContent('Teams work in built-in chats. Choose the built-in agent in Settings › Agents & models.');
    fireEvent.click(screen.getByRole('button', { name: 'Open Agents & models' }));
    expect(settingsLink).toHaveBeenCalledWith('settings/model');
  });

  it('says "No steps" for a team without a plan', async () => {
    store = [team({ plan: undefined, maxParallel: undefined, agents: [] })];
    renderPage();
    expect(await screen.findByText('No steps')).toBeInTheDocument();
    expect(screen.getByText('General subagent only')).toBeInTheDocument();
    expect(screen.queryByText(/up to \d+ at once/)).not.toBeInTheDocument();
  });

  it('explains what a team is when there are none, and says where else one comes from', async () => {
    store = [];
    renderPage();
    expect(await screen.findByText('No teams yet')).toBeInTheDocument();
    expect(screen.getByText(/never what they may do/)).toBeInTheDocument();
    expect(screen.getByText('Or save one from a plan card in a built-in chat.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'New team' })).toBeEnabled();
  });

  it('shows why a file offers nothing', async () => {
    store = [];
    notice = 'The team templates are not valid, so none are offered.';
    renderPage();
    expect(await screen.findByText(/not valid, so none are offered/)).toHaveAttribute('role', 'status');
  });

  it('creates a team under a free name and opens its editor', async () => {
    store = [team({ name: 'New team' })];
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'New team' }));
    expect(bridge.send.mock.calls.some(call => call[0] === MessageType.CREATE_NATIVE_TEAM_TEMPLATE)).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(store).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: 'New team' }));
    fireEvent.click(screen.getByRole('button', { name: 'Create team' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, { name: 'New team 2', agents: [] }));
    await waitFor(() => expect(where()).toBe('/teams/new-1'));
    expect(await screen.findByDisplayValue('New team 2')).toBeInTheDocument();
  });

  it('duplicates a team with its agents, steps and tasks at once', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'More actions for Index' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.CREATE_NATIVE_TEAM_TEMPLATE, {
      name: 'Index copy', description: 'Builds the spatial index', agents: ['postgis', 'gone'], maxParallel: 2, plan: team().plan,
    }));
    expect(await screen.findByRole('heading', { level: 2, name: 'Index copy' })).toBeInTheDocument();
    expect(where()).toBe('/teams');
  });

  it('deletes only after a confirm', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'More actions for Index' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    expect(await screen.findByText('Delete the team Index?')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.DELETE_NATIVE_TEAM_TEMPLATE, expect.anything());
    expect(screen.getByRole('heading', { level: 2, name: 'Index' })).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'More actions for Index' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.DELETE_NATIVE_TEAM_TEMPLATE, { id: 't1' }));
    expect(await screen.findByText('No teams yet')).toBeInTheDocument();
  });

  it('opens the editor from Edit and comes back with Back', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Edit' }));
    expect(where()).toBe('/teams/t1');
    expect(await screen.findByDisplayValue('Index')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Back to teams' }));
    expect(where()).toBe('/teams');
    expect(await screen.findByRole('heading', { level: 2, name: 'Index' })).toBeInTheDocument();
  });
});

describe('the editor', () => {
  it('opens straight on a team named by the path, as a restored window does, and says when it is gone', async () => {
    const view = renderPage('/teams/t1');
    expect(await screen.findByDisplayValue('Index')).toBeInTheDocument();
    view.unmount();
    renderPage('/teams/nope');
    expect(await screen.findByText('This team no longer exists.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Back to teams' }));
    expect(where()).toBe('/teams');
  });

  it('saves the name and the description when the field is left, and only when they changed', async () => {
    renderPage('/teams/t1');
    const name = await screen.findByLabelText('Name');
    fireEvent.blur(name);
    fireEvent.change(name, { target: { value: 'GIS index' } });
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.anything());
    fireEvent.blur(name);
    await waitFor(() => expect(lastUpdate()).toEqual(expect.objectContaining({ id: 't1', name: 'GIS index' })));
    // The saved steps travel with it, not the draft.
    expect(lastUpdate().plan).toEqual(team().plan);
    const description = screen.getByLabelText('Description');
    fireEvent.change(description, { target: { value: 'Faster maps' } });
    fireEvent.blur(description);
    await waitFor(() => expect(lastUpdate()).toEqual(expect.objectContaining({ description: 'Faster maps', name: 'GIS index' })));
  });

  it('puts a refused name back and shows why', async () => {
    refuse = 'A team needs a name.';
    renderPage('/teams/t1');
    const name = await screen.findByLabelText('Name');
    fireEvent.change(name, { target: { value: ' ' } });
    fireEvent.blur(name);
    expect(await screen.findByText('A team needs a name.')).toHaveAttribute('role', 'status');
    await waitFor(() => expect(screen.getByLabelText('Name')).toHaveValue('Index'));
  });

  it('lists the agents that are on, keeps one that is off to be taken out, and saves each choice', async () => {
    renderPage('/teams/t1');
    const group = (await screen.findByText('Subagents', { selector: 'legend' })).closest('fieldset') as HTMLElement;
    expect(within(group).getByRole('checkbox', { name: /crs-reviewer/ })).not.toBeChecked();
    expect(within(group).queryByRole('checkbox', { name: /^off/ })).not.toBeInTheDocument();
    expect(within(group).getByRole('checkbox', { name: /gone/ })).toBeChecked();
    expect(within(group).getByText('The general subagent is always available.')).toBeInTheDocument();
    fireEvent.click(within(group).getByRole('checkbox', { name: /crs-reviewer/ }));
    await waitFor(() => expect(lastUpdate().agents).toEqual(['postgis', 'gone', 'crs-reviewer']));
    fireEvent.click(await within(group).findByRole('checkbox', { name: /gone/ }));
    await waitFor(() => expect(lastUpdate().agents).toEqual(['postgis', 'crs-reviewer']));
  });

  it('shows a refusal that names a step without the step prefix, outside the steps editor', async () => {
    refuse = '[step b] Step b needs a title.';
    renderPage('/teams/t1');
    const name = await screen.findByLabelText('Name');
    fireEvent.change(name, { target: { value: 'Other' } });
    fireEvent.blur(name);
    const message = await screen.findByText('Step b needs a title.');
    expect(message).toHaveAttribute('role', 'status');
    expect(screen.queryByText(/\[step b\]/)).not.toBeInTheDocument();
  });

  it('saves steps clicked right after the name was left, and no save undoes the other', async () => {
    renderPage('/teams/t1');
    const name = await screen.findByLabelText('Name');
    let release!: () => void;
    hold = new Promise<void>(resolve => { release = resolve; });
    fireEvent.change(name, { target: { value: 'GIS index' } });
    fireEvent.change(screen.getByLabelText('Goal'), { target: { value: 'New goal' } });
    fireEvent.blur(name);
    // The name is still being saved: Save steps is not turned off for it.
    const save = screen.getByRole('button', { name: 'Save steps' });
    expect(save).toBeEnabled();
    fireEvent.click(save);
    release();
    await waitFor(() => expect(lastUpdate().plan?.goal).toBe('New goal'));
    expect(lastUpdate().name).toBe('GIS index');
    const updates = bridge.send.mock.calls.filter(call => call[0] === MessageType.UPDATE_NATIVE_TEAM_TEMPLATE);
    expect(updates).toHaveLength(2);
    // The name save went out before the steps, and the steps save did not undo it.
    expect((updates[0][1] as NativeTeamTemplate).name).toBe('GIS index');
    expect((updates[0][1] as NativeTeamTemplate).plan?.goal).toBe('Index the layers');
  });

  it('picks the number of tasks at once, 1 to 8, or the number from Settings', async () => {
    renderPage('/teams/t1');
    const select = await screen.findByLabelText('Tasks at once');
    expect(select).toHaveValue('2');
    expect(offeredOptions(select).map(option => option.label)).toEqual(
      ['Same as Settings (3)', '1', '2', '3', '4', '5', '6', '7', '8'],
    );
    chooseValue(select, '5');
    await waitFor(() => expect(lastUpdate().maxParallel).toBe(5));
    chooseValue(await screen.findByLabelText('Tasks at once'), '');
    await waitFor(() => expect(lastUpdate().maxParallel).toBeUndefined());
  });
});

describe('the steps', () => {
  it('starts a team without steps from "Add a step" and saves them only on Save steps', async () => {
    store = [team({ plan: undefined })];
    renderPage('/teams/t1');
    expect(await screen.findByText('No steps yet')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Add a step' }));
    expect(order()).toEqual(['step-1']);
    // The goal is the lead's to write: a team that never had one shows no field for it.
    expect(screen.queryByLabelText('Goal')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Lock step/ })).not.toBeInTheDocument();
    // The first step is the team's first agent's.
    expect(screen.getByRole('combobox', { name: 'Subagent of step 1' })).toHaveValue('postgis');
    fireEvent.change(screen.getByLabelText('Title of step 1'), { target: { value: 'Scan' } });
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.anything());
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    await waitFor(() => expect(lastUpdate().plan).toEqual({ goal: '', steps: [expect.objectContaining({ id: 'step-1', title: 'Scan', agent: 'postgis', prompt: '' })] }));
    expect(await screen.findByText('Steps saved.')).toHaveAttribute('role', 'status');
    expect(screen.getByRole('button', { name: 'Save steps' })).toBeDisabled();
  });

  it('puts the team\'s agents in order with one click, with nothing to write', async () => {
    store = [team({ agents: ['postgis', 'crs-reviewer'], plan: undefined })];
    renderPage('/teams/t1');
    fireEvent.click(await screen.findByRole('button', { name: 'A step for each subagent, in order' }));
    expect(order()).toEqual(['step-1', 'step-2']);
    // The reviewer waits for the writer, by its number and agent.
    expect(within(stepOf('step-2')).getByRole('checkbox', { name: '1. postgis' })).toBeChecked();
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    await waitFor(() => expect(lastUpdate().plan?.steps).toEqual([
      expect.objectContaining({ id: 'step-1', agent: 'postgis', title: '', prompt: '', depends_on: [], base: 'source' }),
      // A reviewer after a writer starts from what it wrote.
      expect.objectContaining({ id: 'step-2', agent: 'crs-reviewer', title: '', prompt: '', depends_on: ['step-1'], base: 'step-1' }),
    ]));
  });

  it('folds the instructions and the rest of a step away until they are wanted', async () => {
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    // Steps with instructions show them.
    expect(within(stepOf('a')).getByLabelText('Instructions')).toHaveValue('Do a');
    fireEvent.click(screen.getByRole('button', { name: 'Add a step' }));
    const added = stepOf('step-3');
    expect(within(added).queryByLabelText('Instructions')).not.toBeInTheDocument();
    const details = within(added).getByRole('button', { name: 'Instructions and details' });
    expect(details).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(details);
    // An empty box says the lead writes it, from what the step's agent does.
    expect(within(added).getByLabelText('Instructions')).toHaveAttribute('placeholder', expect.stringContaining('Writes SQL'));
  });

  it('keeps Save steps off until something changed, and adds, reorders and removes steps', async () => {
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    expect(order()).toEqual(['a', 'b']);
    const save = screen.getByRole('button', { name: 'Save steps' });
    expect(save).toBeDisabled();
    fireEvent.click(screen.getByRole('button', { name: 'Add a step' }));
    expect(order()).toEqual(['a', 'b', 'step-3']);
    expect(save).toBeEnabled();
    fireEvent.click(screen.getByRole('button', { name: 'Move step 1 down' }));
    expect(order()).toEqual(['b', 'a', 'step-3']);
    fireEvent.click(screen.getByRole('button', { name: 'Delete step 3' }));
    expect(order()).toEqual(['b', 'a']);
    fireEvent.change(screen.getByLabelText('Goal'), { target: { value: 'New goal' } });
    fireEvent.click(save);
    await waitFor(() => expect(lastUpdate().plan).toEqual({ goal: 'New goal', steps: [expect.objectContaining({ id: 'b' }), expect.objectContaining({ id: 'a' })] }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save steps' })).toBeDisabled());
  });

  it('shows what the core kept after a save, and calls the steps saved', async () => {
    normalise = saved => ({
      ...saved,
      plan: saved.plan && { steps: saved.plan.steps.map(item => ({ ...item, title: item.title.trim() })), goal: saved.plan.goal },
    } as NativeTeamTemplate);
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    fireEvent.change(screen.getByLabelText('Title of step 1'), { target: { value: '  Scan  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    expect(await screen.findByText('Steps saved.')).toBeInTheDocument();
    expect(screen.getByLabelText('Title of step 1')).toHaveValue('Scan');
    expect(screen.getByRole('button', { name: 'Save steps' })).toBeDisabled();
  });

  it('is not dirty when the core hands the same steps back with their keys in another order', async () => {
    normalise = saved => ({ ...saved, plan: saved.plan && { steps: saved.plan.steps, goal: saved.plan.goal } } as NativeTeamTemplate);
    renderPage('/teams/t1');
    const name = await screen.findByLabelText('Name');
    fireEvent.change(name, { target: { value: 'GIS index' } });
    fireEvent.blur(name);
    await waitFor(() => expect(lastUpdate()).toEqual(expect.objectContaining({ name: 'GIS index' })));
    await act(async () => {});
    expect(screen.getByRole('button', { name: 'Save steps' })).toBeDisabled();
  });

  it('takes an agent off the draft steps when it is unchecked from the team', async () => {
    store = [team({ plan: { goal: 'g', steps: [step('a', { agent: 'postgis' }), step('b')] } })];
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    expect(screen.getByRole('button', { name: 'Save steps' })).toBeDisabled();
    fireEvent.click(screen.getByRole('checkbox', { name: /postgis/ }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save steps' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    await waitFor(() => expect(lastUpdate().plan?.steps[0].agent).toBeUndefined());
    expect(lastUpdate().agents).toEqual(['gone']);
    expect(await screen.findByText('Steps saved.')).toBeInTheDocument();
  });

  it('goes back to disabled when an edit is undone', async () => {
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    fireEvent.change(screen.getByLabelText('Goal'), { target: { value: 'x' } });
    expect(screen.getByRole('button', { name: 'Save steps' })).toBeEnabled();
    fireEvent.change(screen.getByLabelText('Goal'), { target: { value: 'Index the layers' } });
    expect(screen.getByRole('button', { name: 'Save steps' })).toBeDisabled();
  });

  it('removes all steps with Save steps, not at once', async () => {
    renderPage('/teams/t1');
    fireEvent.click(await screen.findByRole('button', { name: 'Remove all steps' }));
    expect(screen.getByText('No steps yet')).toBeInTheDocument();
    expect(bridge.send).not.toHaveBeenCalledWith(MessageType.UPDATE_NATIVE_TEAM_TEMPLATE, expect.anything());
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    await waitFor(() => expect(lastUpdate().plan).toBeUndefined());
  });

  it('shows a refusal that names a step under that step, and keeps the draft', async () => {
    refuse = '[step b] Step b needs a title.';
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    fireEvent.change(screen.getByLabelText('Title of step 2'), { target: { value: '' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    const message = await within(stepOf('b')).findByText('Step b needs a title.');
    expect(message).toHaveAttribute('role', 'status');
    expect(within(stepOf('a')).queryByText('Step b needs a title.')).not.toBeInTheDocument();
    expect(document.querySelector('[data-teams-error]')).not.toBeInTheDocument();
    // What was typed is still there, and a new edit clears the message.
    expect(screen.getByLabelText('Title of step 2')).toHaveValue('');
    fireEvent.change(screen.getByLabelText('Title of step 2'), { target: { value: 'B' } });
    expect(screen.queryByText('Step b needs a title.')).not.toBeInTheDocument();
  });

  it('shows any other refusal under the list', async () => {
    refuse = 'The plan has a cycle.';
    renderPage('/teams/t1');
    await screen.findByLabelText('Goal');
    fireEvent.change(screen.getByLabelText('Goal'), { target: { value: 'Other' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save steps' }));
    const message = await screen.findByText('The plan has a cycle.');
    expect(message).toHaveAttribute('role', 'status');
    expect(message).toHaveAttribute('data-team-steps-error');
    expect(editor()).toContainElement(message);
  });
});

describe('the look and the pushes', () => {
  it('saves a picked colour and icon once the picking stops, and Default takes it off again', async () => {
    renderPage('/teams/t1');
    await screen.findByDisplayValue('Index');
    fireEvent.click(screen.getByRole('radio', { name: 'Green' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Purple' }));
    fireEvent.click(screen.getByRole('radio', { name: 'Rocket' }));
    await waitFor(() => expect(lastUpdate()).toMatchObject({ id: 't1', color: 'purple', icon: 'rocket' }));
    // Arrowing through the row saves once, not once per pick.
    expect(bridge.send.mock.calls.filter(call => call[0] === MessageType.UPDATE_NATIVE_TEAM_TEMPLATE)).toHaveLength(1);
    expect(document.querySelector('[data-team-editor] [data-appearance] [data-identity-mark]')).toHaveAttribute('data-identity-color', 'purple');

    fireEvent.click(screen.getByRole('radio', { name: /^Default color/ }));
    await waitFor(() => expect(lastUpdate().color).toBeUndefined());
    expect(lastUpdate().icon).toBe('rocket');
  });

  it('reads the teams again when the core says another window changed them', async () => {
    const pushes = new Map<string, () => void>();
    bridge.subscribe.mockImplementation(((type: string, handler: () => void) => {
      pushes.set(type, handler);
      return () => {};
    }) as never);
    renderPage();
    await screen.findByRole('heading', { level: 2, name: 'Index' });
    store = [...store, team({ id: 't2', name: 'Tiles' })];
    await act(async () => { pushes.get(MessageType.NATIVE_TEAM_TEMPLATES_UPDATED)?.(); });
    expect(await screen.findByRole('heading', { level: 2, name: 'Tiles' })).toBeInTheDocument();
  });
});
