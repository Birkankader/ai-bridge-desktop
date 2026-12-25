import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation, useNavigate } from 'react-router-dom';
import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import {
  MessageType,
  type NativeAgentDetail,
  type NativeAgentDraft,
  type NativeAgentList,
  type NativeModelList,
  type NativeTeamTemplate,
  type NativeToolCatalogue,
} from '@/shared';

const bridge = vi.hoisted(() => ({ send: vi.fn(), subscribe: vi.fn(() => () => {}), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => ({ block: null, start: vi.fn() }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));

import { TeamsPage } from '../TeamsPage';
import { resetEditorMemory } from '../agents/editorMemory';
import { DRAFT_TIMEOUT_MS } from '../DraftBox';

const STALE = "This subagent's file changed outside the app since it was opened. Open it again and repeat the change.";

const textOf = (agent: Pick<NativeAgentDetail, 'description' | 'instructions'>) => `---\ndescription: ${agent.description}\n---\n${agent.instructions}`;

let digests = 0;
function detail(name: string, patch: Partial<NativeAgentDetail> = {}): NativeAgentDetail {
  const base: NativeAgentDetail = {
    name, source: 'user', plugin: null, editable: true, path: `C:\\Users\\someone\\.ai-bridge\\agents\\${name}.md`,
    description: `Does ${name} work`, instructions: `You are ${name}.`, tools: null, readOnly: false, color: null, icon: null,
    problem: null, enabled: true, text: null, sha256: `sha-${++digests}`, replaces: null, teams: [],
  };
  const made = { ...base, ...patch };
  if (patch.text === undefined && made.text === null) made.text = textOf(made);
  return made;
}

/** The core's agents: what each GET_NATIVE_AGENT answers, in list order. */
let store: NativeAgentDetail[] = [];
/** What an app's or a plugin's agent under a name was before the user's copy hid it. */
let hidden: Record<string, NativeAgentDetail> = {};
let templates: NativeTeamTemplate[] = [];
let refuse: string | undefined;
let importAnswer: 'cancelled' | NativeAgentDetail = 'cancelled';
/** The model's draft of a new agent, or a promise the test settles when it likes. */
let agentDraft: NativeAgentDraft | Error | Promise<NativeAgentDraft> = { name: null, description: null, instructions: '', tools: null, readOnly: false };
/** What GET_NATIVE_MODELS answers; null is a core that cannot say. */
let models: NativeModelList | null = null;
/** The active profile's models beside its main one, as GET_NATIVE_PROVIDER names them; null is a core that cannot say. */
let helpers: { embeddingModel?: string; transcriptionModel?: string } | null = null;

const catalogue: NativeToolCatalogue = {
  groups: ['read', 'search', 'edit'],
  tools: [
    { name: 'read_file', group: 'read', summary: 'Reads a file' },
    { name: 'search_files', group: 'search', summary: 'Searches files' },
    { name: 'edit_file', group: 'edit', summary: 'Edits a file' },
  ],
};

function teamsOf(name: string) {
  return templates.filter(template => template.agents.includes(name)).map(template => ({ id: template.id, name: template.name }));
}

function list(): NativeAgentList {
  return {
    folder: 'C:\\Users\\someone\\.ai-bridge\\agents',
    notice: null,
    budget: { used: 3 * 1024, max: 12 * 1024 },
    agents: store.map(agent => ({
      name: agent.name, description: agent.description, enabled: agent.enabled, problem: agent.problem,
      readOnly: agent.readOnly, tools: agent.tools, source: agent.source, plugin: agent.plugin,
      color: agent.color, icon: agent.icon, model: agent.model ?? null, bundled: agent.source === 'app',
    })),
  };
}

function find(name: string) {
  const agent = store.find(item => item.name === name);
  if (!agent) throw new Error(`No agent is named ${name}.`);
  return { ...agent, teams: teamsOf(name) };
}

function write(name: string, payload: Record<string, unknown>, base: Partial<NativeAgentDetail> = {}): NativeAgentDetail {
  const fields = typeof payload.raw === 'string'
    ? { description: 'From text', instructions: payload.raw.split('---\n').pop() ?? '', text: payload.raw, problem: null }
    : {
      description: payload.description as string, instructions: payload.instructions as string,
      tools: payload.tools as string[] | null, readOnly: payload.readOnly as boolean, problem: null,
      model: (payload.model ?? null) as string | null,
      color: (payload.color ?? null) as NativeAgentDetail['color'], icon: (payload.icon ?? null) as NativeAgentDetail['icon'],
      text: undefined,
    };
  const saved = detail(name, { ...base, ...fields, source: 'user', plugin: null, editable: true, path: `C:\\Users\\someone\\.ai-bridge\\agents\\${name}.md` } as Partial<NativeAgentDetail>);
  if (fields.text === undefined) saved.text = textOf(saved);
  return saved;
}

beforeEach(() => {
  resetEditorMemory();
  digests = 0;
  store = [
    detail('postgis', { tools: ['read_file', 'mcp__postgres__query'], readOnly: false }),
    detail('gis-crs-reviewer', { source: 'app', editable: false, path: null, readOnly: true }),
    detail('mapper', { source: 'plugin', plugin: 'gis-kit', editable: false, path: null }),
    detail('broken', { problem: 'frontmatter', enabled: false, text: 'description without a fence' }),
  ];
  hidden = {};
  templates = [{ id: 't1', name: 'Index', description: '', agents: ['postgis'], createdAt: null, updatedAt: null } as unknown as NativeTeamTemplate];
  refuse = undefined;
  importAnswer = 'cancelled';
  agentDraft = { name: null, description: null, instructions: '', tools: null, readOnly: false };
  models = null;
  helpers = null;
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown> = {}) => {
    const name = payload.name as string;
    switch (type) {
      case MessageType.GET_NATIVE_AGENTS: return list();
      case MessageType.GET_NATIVE_TEAM_TEMPLATES: return { templates };
      case MessageType.GET_NATIVE_TOOLS: return catalogue;
      case MessageType.GET_NATIVE_MODELS:
        if (!models) throw new Error('No provider is set up.');
        return models;
      case MessageType.GET_NATIVE_PROVIDER:
        if (!helpers) throw new Error('The provider file cannot be read.');
        return helpers;
      case MessageType.GET_NATIVE_AGENT: return find(name);
      case MessageType.SET_NATIVE_AGENT_ENABLED:
        store = store.map(agent => (agent.name === name ? { ...agent, enabled: payload.enabled as boolean } : agent));
        return list();
      case MessageType.CREATE_NATIVE_AGENT: {
        if (refuse) throw new Error(refuse);
        const existing = store.find(agent => agent.name.toLowerCase() === name.toLowerCase());
        if (existing?.source === 'user') throw new Error(`[field name] You already have a subagent named ${name}.`);
        const replaces = existing ? (existing.source === 'app' ? { source: 'app' as const } : { source: 'plugin' as const, plugin: existing.plugin ?? '' }) : null;
        if (existing) hidden[name] = existing;
        const saved = write(name, payload, { replaces });
        store = existing ? store.map(agent => (agent.name === name ? saved : agent)) : [...store, saved];
        return { agent: { ...saved, teams: teamsOf(name) }, agents: list(), replaces };
      }
      case MessageType.UPDATE_NATIVE_AGENT: {
        const current = find(name);
        if (payload.baseDigest !== current.sha256) throw new Error(STALE);
        if (refuse) throw new Error(refuse);
        const to = (payload.newName as string | undefined) ?? name;
        const followed = to !== name ? teamsOf(name) : [];
        if (to !== name) templates = templates.map(template => ({ ...template, agents: template.agents.map(agent => (agent === name ? to : agent)) }));
        const saved = write(to, payload, { replaces: current.replaces, enabled: current.enabled });
        store = store.map(agent => (agent.name === name ? saved : agent));
        return { agent: { ...saved, teams: teamsOf(to) }, agents: list(), replaces: saved.replaces, teams: followed, ...(to !== name ? { renamed: { from: name, to } } : {}) };
      }
      case MessageType.DELETE_NATIVE_AGENT: {
        const current = find(name);
        if (payload.baseDigest !== undefined && payload.baseDigest !== current.sha256) throw new Error(STALE);
        const back = hidden[name];
        delete hidden[name];
        store = back ? store.map(agent => (agent.name === name ? back : agent)) : store.filter(agent => agent.name !== name);
        return { agents: list(), teams: teamsOf(name), restored: back ? (back.source === 'app' ? { source: 'app' } : { source: 'plugin', plugin: back.plugin }) : null };
      }
      case MessageType.IMPORT_NATIVE_AGENT: {
        if (importAnswer === 'cancelled') return { status: 'cancelled' };
        store = [...store, importAnswer];
        return { status: 'ok', agent: importAnswer, agents: list(), replaces: null };
      }
      case MessageType.WRITE_NATIVE_AGENT_DRAFT: {
        const answer = await agentDraft;
        if (answer instanceof Error) throw answer;
        return answer;
      }
      case MessageType.OPEN_FILE:
      case MessageType.REVEAL_PATH:
        return {};
      default:
        throw new Error(`unexpected ${type}`);
    }
  });
});

afterEach(() => {
  cleanup();
  resetEditorMemory();
});

function Where() {
  const navigate = useNavigate();
  return (
    <>
      <p data-testid="where">{useLocation().pathname}</p>
      {/* A way out that does not ask, as the rail and the palette are. */}
      <button type="button" onClick={() => navigate('/sessions/new')}>Go to a chat</button>
      <button type="button" onClick={() => navigate('/agents/postgis')}>Come back to postgis</button>
    </>
  );
}

function renderPage(path = '/agents', state?: unknown) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: path, state }]}>
      <Where />
      <Routes>
        <Route path="/teams/*" element={<TeamsPage />} />
        <Route path="/agents/*" element={<TeamsPage />} />
        <Route path="/skills/*" element={<TeamsPage />} />
        <Route path="/sessions/*" element={<p>A chat</p>} />
      </Routes>
    </MemoryRouter>,
  );
}

const where = () => screen.getByTestId('where').textContent;
const card = (name: string) => document.querySelector(`[data-agent="${name}"]`) as HTMLElement;
const sent = (type: MessageType) => bridge.send.mock.calls.filter(call => call[0] === type).map(call => call[1] as Record<string, unknown>);
const dialog = () => screen.getByRole('dialog');

describe('the tab row', () => {
  it('names the three tabs of one area and marks the one open', async () => {
    renderPage();
    const tabs = screen.getByRole('navigation', { name: 'Subagents, skills and teams' });
    expect(within(tabs).getAllByRole('link').map(link => link.textContent)).toEqual(['Subagents', 'Skills', 'Teams']);
    expect(within(tabs).getByRole('link', { name: 'Subagents' })).toHaveAttribute('aria-current', 'page');
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent('Subagents');
    fireEvent.click(within(tabs).getByRole('link', { name: 'Skills' }));
    await waitFor(() => expect(where()).toBe('/skills'));
  });
});

describe('the list', () => {
  it('shows each agent with its source, read only, its tools, the teams that use it and a switch', async () => {
    renderPage();
    await screen.findByRole('heading', { level: 2, name: 'postgis' });
    expect(within(card('postgis')).getByText('Yours · 2 tools')).toBeInTheDocument();
    expect(within(card('postgis')).getByText('Does postgis work')).toHaveClass('line-clamp-2');
    expect(within(card('postgis')).getByText('Used by the team Index')).toBeInTheDocument();
    expect(within(card('postgis')).getByRole('button', { name: 'Edit' })).toBeEnabled();
    expect(within(card('gis-crs-reviewer')).getByText('Comes with the app · Read only · All tools')).toBeInTheDocument();
    expect(within(card('gis-crs-reviewer')).getByRole('button', { name: 'View' })).toBeEnabled();
    expect(within(card('mapper')).getByText('From the plugin gis-kit · All tools')).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: 'Use postgis' })).toBeChecked();
    expect(screen.getByText("The enabled subagents' descriptions use 3 of 12 KiB, sent with every request.")).toBeInTheDocument();
  });

  it('shows a file that does not load with its reason, its switch off, and Fix', async () => {
    renderPage();
    await screen.findByRole('heading', { level: 2, name: 'broken' });
    expect(card('broken').querySelector('[data-agent-problem]')?.textContent).toMatch(/closed frontmatter/);
    expect(screen.getByRole('switch', { name: 'Use broken' })).toBeDisabled();
    fireEvent.click(within(card('broken')).getByRole('button', { name: 'Fix' }));
    expect(where()).toBe('/agents/broken');
  });

  it('turns an agent off with its switch', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('switch', { name: 'Use postgis' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SET_NATIVE_AGENT_ENABLED, { name: 'postgis', enabled: false }));
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Use postgis' })).not.toBeChecked());
  });

  it('saves a copy at once under a free name and stays on the list', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'More actions for postgis' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }));
    await waitFor(() => expect(sent(MessageType.CREATE_NATIVE_AGENT)).toEqual([{
      name: 'postgis-copy', description: 'Does postgis work', instructions: 'You are postgis.',
      tools: ['read_file', 'mcp__postgres__query'], readOnly: false, model: null, color: null, icon: null,
    }]));
    expect(await screen.findByRole('heading', { level: 2, name: 'postgis-copy' })).toBeInTheDocument();
    expect(where()).toBe('/agents');
  });

  it('offers Delete only for an agent of your own, and asks first, naming the teams that use it', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'More actions for gis-crs-reviewer' }));
    expect(screen.queryByRole('menuitem', { name: 'Delete' })).toBeNull();
    fireEvent.keyDown(screen.getByRole('menu'), { key: 'Escape' });

    fireEvent.click(screen.getByRole('button', { name: 'More actions for postgis' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    expect(await screen.findByText('Delete the subagent postgis?')).toBeInTheDocument();
    expect(within(dialog()).getByText(/The team Index names it: it keeps the name and shows the subagent as off\./)).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Cancel' }));
    expect(sent(MessageType.DELETE_NATIVE_AGENT)).toEqual([]);

    // The list is busy until the question is answered.
    await waitFor(() => expect(screen.getByRole('button', { name: 'More actions for postgis' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'More actions for postgis' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Delete' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(sent(MessageType.DELETE_NATIVE_AGENT)).toEqual([{ name: 'postgis', baseDigest: 'sha-1' }]));
    await waitFor(() => expect(card('postgis')).toBeNull());
  });

  it('imports a file through the dialog on the computer and opens what it saved; a closed dialog does nothing', async () => {
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'Import subagent file…' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.IMPORT_NATIVE_AGENT, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS }));
    expect(where()).toBe('/agents');

    importAnswer = detail('imported');
    fireEvent.click(screen.getByRole('button', { name: 'Import subagent file…' }));
    await waitFor(() => expect(where()).toBe('/agents/imported'));
    expect(await screen.findByDisplayValue('Does imported work')).toBeInTheDocument();
  });

  it('shows a refusal of a list action above the list, without the field prefix', async () => {
    refuse = '[field name] The agents folder cannot be written.';
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'More actions for postgis' }));
    fireEvent.click(screen.getByRole('menuitem', { name: 'Duplicate' }));
    expect(await screen.findByText('The agents folder cannot be written.')).toHaveAttribute('data-agents-error');
  });

  it('says what an agent is when there are none', async () => {
    store = [];
    renderPage();
    expect(await screen.findByText('No subagents yet')).toBeInTheDocument();
    expect(document.querySelector('[data-agents-empty]')).toHaveTextContent(/hand a task to/);
    expect(screen.getByRole('button', { name: 'New subagent' })).toBeEnabled();
  });
});

describe('a new agent', () => {
  it('opens from New agent under a free name, counts what is typed, and opens the saved agent', async () => {
    store = [...store, detail('new-agent')];
    renderPage();
    fireEvent.click(await screen.findByRole('button', { name: 'New subagent' }));
    expect(where()).toBe('/agents');
    expect(await screen.findByRole('heading', { level: 2, name: 'New subagent' })).toBeInTheDocument();
    expect(screen.getByLabelText('Name')).toHaveValue('new-agent-2');
    expect(screen.getByText('Not saved yet')).toBeInTheDocument();
    expect(screen.getByText('The file is written when you save.')).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText('When to use it'), { target: { value: 'Checks\nthe tiles' } });
    expect(screen.getByLabelText('When to use it')).toHaveValue('Checks the tiles');
    expect(screen.getByText('16 / 1024')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Instructions'), { target: { value: 'Look at every tile.' } });
    fireEvent.click(screen.getByRole('radio', { name: 'Blue' }));
    fireEvent.click(screen.getByRole('button', { name: 'Create subagent' }));

    await waitFor(() => expect(sent(MessageType.CREATE_NATIVE_AGENT)).toEqual([{
      name: 'new-agent-2', description: 'Checks the tiles', instructions: 'Look at every tile.', tools: null, readOnly: false, model: null, color: 'blue', icon: null,
    }]));
    await waitFor(() => expect(where()).toBe('/agents/new-agent-2'));
    expect(await screen.findByText('Subagent created.')).toBeInTheDocument();
    // The saved agent opens from what the save answered, without asking again.
    expect(sent(MessageType.GET_NATIVE_AGENT)).toEqual([]);
  });

  it('opens straight on the editor when asked for with the location state, as the palette does', async () => {
    renderPage('/agents', { newAgent: true });
    expect(await screen.findByLabelText('Name')).toHaveValue('new-agent');
  });

  it('says what is wrong with a name as it is typed: a character, a name of yours, or one that replaces another', async () => {
    renderPage('/agents', { newAgent: true });
    const name = await screen.findByLabelText('Name');
    fireEvent.change(name, { target: { value: 'my agent!' } });
    expect(screen.getByText('Not allowed in a name: ␣ !')).toBeInTheDocument();
    expect(name).toHaveAttribute('aria-invalid', 'true');
    fireEvent.change(name, { target: { value: 'PostGIS' } });
    expect(screen.getByText('You already have a subagent with this name.')).toBeInTheDocument();
    fireEvent.change(name, { target: { value: 'gis-crs-reviewer' } });
    expect(screen.getByText('Saved under this name, it replaces the subagent that comes with the app.')).toBeInTheDocument();
    fireEvent.change(name, { target: { value: 'mapper' } });
    expect(screen.getByText('Saved under this name, it replaces the subagent from the plugin gis-kit.')).toBeInTheDocument();
  });

  it('shows a refusal under the field it names, and keeps what was typed', async () => {
    refuse = '[field description] An agent needs a description.';
    renderPage('/agents', { newAgent: true });
    fireEvent.change(await screen.findByLabelText('Instructions'), { target: { value: 'Something' } });
    fireEvent.click(screen.getByRole('button', { name: 'Create subagent' }));
    expect(await screen.findByText('An agent needs a description.')).toHaveAttribute('data-field-error', 'description');
    expect(screen.getByLabelText('Instructions')).toHaveValue('Something');
    expect(where()).toBe('/agents');
  });
});

describe('the editor', () => {
  it('opens an agent named by the path with its fields, its tools and its file', async () => {
    renderPage('/agents/postgis');
    expect(await screen.findByLabelText('Name')).toHaveValue('postgis');
    expect(screen.getByLabelText('When to use it')).toHaveValue('Does postgis work');
    expect(screen.getByLabelText('Instructions')).toHaveValue('You are postgis.');
    expect(screen.getByRole('radio', { name: 'Only these' })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: /read_file/ })).toBeChecked();
    expect(screen.getByRole('checkbox', { name: /edit_file/ })).not.toBeChecked();
    // A name the core's list does not hold stays, and says what it is.
    const other = document.querySelector('[data-tool-group="other"]') as HTMLElement;
    expect(within(other).getByText('mcp__postgres__query')).toBeInTheDocument();
    expect(within(other).getByText('MCP tool')).toBeInTheDocument();
    // Nothing changed yet: Save waits.
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();

    fireEvent.click(screen.getByText('File'));
    expect(screen.getByText('C:\\Users\\someone\\.ai-bridge\\agents\\postgis.md')).toBeInTheDocument();
    expect(document.querySelector('[data-agent-file-text]')).toHaveTextContent('You are postgis.');
    fireEvent.click(screen.getByRole('button', { name: 'Show in folder' }));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.REVEAL_PATH, { path: 'C:\\Users\\someone\\.ai-bridge\\agents\\postgis.md' });
    fireEvent.click(screen.getByRole('button', { name: 'Open file' }));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.OPEN_FILE, { filePath: 'C:\\Users\\someone\\.ai-bridge\\agents\\postgis.md' });
  });

  it('saves the fields with the digest it opened and stays, saying so', async () => {
    renderPage('/agents/postgis');
    fireEvent.change(await screen.findByLabelText('When to use it'), { target: { value: 'Writes PostGIS SQL' } });
    fireEvent.click(screen.getByRole('checkbox', { name: /edit_file/ }));
    fireEvent.click(screen.getByRole('checkbox', { name: 'Read only' }));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_AGENT)).toEqual([{
      name: 'postgis', baseDigest: 'sha-1', description: 'Writes PostGIS SQL', instructions: 'You are postgis.',
      tools: ['read_file', 'mcp__postgres__query', 'edit_file'], readOnly: true, model: null, color: null, icon: null,
    }]));
    expect(await screen.findByText('Saved.')).toBeInTheDocument();
    expect(where()).toBe('/agents/postgis');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
  });

  it('names the model an agent runs on, offers the provider\'s list and warns about a model it does not list', async () => {
    store = store.map(agent => (agent.name === 'postgis' ? { ...agent, model: 'doc-reader' } : agent));
    models = { models: ['GLM-5.3-Flash', 'doc-reader'], source: 'gateway' };
    renderPage('/agents/postgis');
    const model = await screen.findByLabelText('Model');
    expect(model).toHaveValue('doc-reader');
    expect(model).toHaveAttribute('placeholder', "The chat's own model");
    await waitFor(() => expect(document.querySelectorAll('[data-agent-model] datalist option')).toHaveLength(2));
    expect(document.querySelector('[data-agent-model-unlisted]')).toBeNull();
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();

    // A model the provider's own list does not hold is said before the save, and can still be saved.
    fireEvent.change(model, { target: { value: ' vision-9 ' } });
    expect(document.querySelector('[data-agent-model-unlisted]')).toHaveTextContent('The provider does not list this model.');
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_AGENT)).toHaveLength(1));
    expect(sent(MessageType.UPDATE_NATIVE_AGENT)[0]).toMatchObject({ name: 'postgis', model: 'vision-9' });
    expect(await screen.findByText('Saved.')).toBeInTheDocument();

    // Emptied, the agent goes back to the chat's own model: the save says so with null.
    fireEvent.change(screen.getByLabelText('Model'), { target: { value: '' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_AGENT)).toHaveLength(2));
    expect(sent(MessageType.UPDATE_NATIVE_AGENT)[1]).toMatchObject({ model: null });
  });

  it('offers only models that can chat, and warns of none the provider does list', async () => {
    models = { models: ['GLM-5.3-Flash', 'embedder', 'listener'], source: 'gateway' };
    helpers = { embeddingModel: 'embedder', transcriptionModel: 'listener' };
    renderPage('/agents/postgis');
    const model = await screen.findByLabelText('Model');
    const offered = () => [...document.querySelectorAll('[data-agent-model] datalist option')].map(option => option.getAttribute('value'));
    await waitFor(() => expect(offered()).toEqual(['GLM-5.3-Flash']));
    // Not offered is not unknown: the provider does list it.
    fireEvent.change(model, { target: { value: 'listener' } });
    expect(document.querySelector('[data-agent-model-unlisted]')).toBeNull();
  });

  it('says nothing about a model when the provider gave no list, and shows a refusal under the field', async () => {
    models = { models: ['GLM-5.3-Flash'], source: 'default', error: 'HTTP 502' };
    refuse = '[field model] A model ID can be at most 256 bytes.';
    renderPage('/agents/postgis');
    const model = await screen.findByLabelText('Model');
    fireEvent.change(model, { target: { value: 'anything' } });
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_MODELS, {}));
    expect(document.querySelector('[data-agent-model-unlisted]')).toBeNull();
    expect(document.querySelector('[data-agent-model] datalist')).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('A model ID can be at most 256 bytes.')).toHaveAttribute('data-field-error', 'model');
  });

  it('shows the model on the agent\'s card', async () => {
    store = store.map(agent => (agent.name === 'postgis' ? { ...agent, model: 'doc-reader' } : agent));
    renderPage();
    expect(await screen.findByText(/Model: doc-reader/)).toBeInTheDocument();
  });

  it('adds a tool by name, and refuses one that is not a tool name', async () => {
    renderPage('/agents/postgis');
    const add = await screen.findByLabelText('Add a tool by name');
    fireEvent.change(add, { target: { value: 'not a tool' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(screen.getByText('A tool name has 1 to 64 letters, digits, - and _.')).toBeInTheDocument();
    fireEvent.change(add, { target: { value: 'mystery_tool' } });
    fireEvent.keyDown(add, { key: 'Enter' });
    expect(screen.getByText('mystery_tool')).toBeInTheDocument();
    expect(screen.getByText('unknown tool')).toBeInTheDocument();
    // Every tool, then Only these again, brings the list back.
    fireEvent.click(screen.getByRole('radio', { name: 'Every tool the task has' }));
    expect(screen.queryByText('mystery_tool')).toBeNull();
    fireEvent.click(screen.getByRole('radio', { name: 'Only these' }));
    expect(screen.getByText('mystery_tool')).toBeInTheDocument();
  });

  it('says when the file changed outside the app, saves nothing, and reads it again on Reload', async () => {
    renderPage('/agents/postgis');
    fireEvent.change(await screen.findByLabelText('When to use it'), { target: { value: 'Mine' } });
    // Another editor writes the file meanwhile.
    store = store.map(agent => (agent.name === 'postgis' ? { ...agent, description: 'Theirs', sha256: 'sha-other' } : agent));
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText("This subagent's file changed outside the app since you opened it. Nothing was saved.")).toBeInTheDocument();
    expect(screen.getByLabelText('When to use it')).toHaveValue('Mine');
    fireEvent.click(screen.getByRole('button', { name: 'Reload' }));
    await waitFor(() => expect(screen.getByLabelText('When to use it')).toHaveValue('Theirs'));
    expect(document.querySelector('[data-agent-stale]')).toBeNull();
  });

  it('asks before a rename that teams follow, naming them, and opens the new name', async () => {
    renderPage('/agents/postgis');
    fireEvent.change(await screen.findByLabelText('Name'), { target: { value: 'postgis-sql' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('Rename postgis to postgis-sql?')).toBeInTheDocument();
    expect(within(dialog()).getByText('The team Index names this subagent and will name postgis-sql instead.')).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Cancel' }));
    expect(sent(MessageType.UPDATE_NATIVE_AGENT)).toEqual([]);

    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Rename and save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_AGENT)[0]).toMatchObject({ name: 'postgis', newName: 'postgis-sql', baseDigest: 'sha-1' }));
    await waitFor(() => expect(where()).toBe('/agents/postgis-sql'));
    expect(await screen.findByText('Saved. The team Index now names postgis-sql.')).toBeInTheDocument();
  });

  it("opens the app's agent read-only with Customize, which saves your copy under its name; Restore brings the app's back", async () => {
    renderPage('/agents/gis-crs-reviewer');
    expect(await screen.findByLabelText('Name')).toHaveAttribute('readonly');
    expect(screen.getByLabelText('Instructions')).toHaveAttribute('readonly');
    expect(screen.queryByRole('button', { name: 'Save' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Customize' }));
    await waitFor(() => expect(sent(MessageType.CREATE_NATIVE_AGENT)).toEqual([{
      name: 'gis-crs-reviewer', raw: textOf({ description: 'Does gis-crs-reviewer work', instructions: 'You are gis-crs-reviewer.' }),
    }]));
    expect(await screen.findByText("Your copy is saved and replaces the app's subagent.")).toBeInTheDocument();
    expect(where()).toBe('/agents/gis-crs-reviewer');
    expect(screen.getByLabelText('Instructions')).not.toHaveAttribute('readonly');
    expect(screen.getByText('Your copy replaces the subagent that comes with the app.')).toBeInTheDocument();
    // Your copy of the app's agent is restored, not deleted.
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: "Restore the app's version" }));
    expect(await screen.findByText("Restore the app's gis-crs-reviewer?")).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Restore' }));
    await waitFor(() => expect(sent(MessageType.DELETE_NATIVE_AGENT)).toHaveLength(1));
    expect(await screen.findByText('The subagent that comes with the app is back.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Customize' })).toBeInTheDocument();
  });

  it("duplicates a plugin's agent as your own under a free name and opens the copy", async () => {
    renderPage('/agents/mapper');
    expect(await screen.findByText(/This subagent comes from the plugin gis-kit/)).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Duplicate as your own' }));
    await waitFor(() => expect(sent(MessageType.CREATE_NATIVE_AGENT)[0]).toMatchObject({ name: 'mapper-copy', description: 'Does mapper work' }));
    await waitFor(() => expect(where()).toBe('/agents/mapper-copy'));
    expect(await screen.findByText('A copy of mapper, saved.')).toBeInTheDocument();
  });

  it('opens a file that does not load as its text, says why, and saves the text as it is', async () => {
    renderPage('/agents/broken');
    const text = await screen.findByLabelText('File text');
    expect(text).toHaveValue('description without a fence');
    expect(screen.getByText(/This file does not load: The file needs a closed frontmatter/)).toBeInTheDocument();
    expect(screen.queryByLabelText('When to use it')).toBeNull();
    fireEvent.change(text, { target: { value: '---\ndescription: Fixed\n---\nBody' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(sent(MessageType.UPDATE_NATIVE_AGENT)).toEqual([{
      name: 'broken', baseDigest: 'sha-4', raw: '---\ndescription: Fixed\n---\nBody',
    }]));
  });

  it('shows a refusal of the text under the text', async () => {
    refuse = '[field description] The description is longer than 1024 characters.';
    renderPage('/agents/broken');
    fireEvent.change(await screen.findByLabelText('File text'), { target: { value: 'changed' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText('The description is longer than 1024 characters.')).toHaveAttribute('data-field-error', 'raw');
  });

  it('turns a valid file into its text and back while nothing is unsaved', async () => {
    renderPage('/agents/postgis');
    fireEvent.click(await screen.findByRole('button', { name: 'Edit as text' }));
    expect(screen.getByLabelText('File text')).toHaveValue(textOf({ description: 'Does postgis work', instructions: 'You are postgis.' }));
    fireEvent.change(screen.getByLabelText('File text'), { target: { value: 'changed' } });
    expect(screen.getByRole('button', { name: 'Back to the form' })).toBeDisabled();
    // Discarding keeps the text mode the user chose.
    fireEvent.click(screen.getByRole('button', { name: 'Discard changes' }));
    expect(screen.getByLabelText('File text')).toHaveValue(textOf({ description: 'Does postgis work', instructions: 'You are postgis.' }));
    fireEvent.click(screen.getByRole('button', { name: 'Back to the form' }));
    expect(screen.getByLabelText('Name')).toHaveValue('postgis');
  });

  it('deletes your own agent after a confirm and goes back to the list', async () => {
    renderPage('/agents/postgis');
    fireEvent.click(await screen.findByRole('button', { name: 'Delete' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(where()).toBe('/agents'));
    expect(sent(MessageType.DELETE_NATIVE_AGENT)).toEqual([{ name: 'postgis', baseDigest: 'sha-1' }]);
  });
});

describe('unsaved changes', () => {
  it('asks before Back or another tab leaves them, and stays when told to', async () => {
    renderPage('/agents/postgis');
    fireEvent.change(await screen.findByLabelText('When to use it'), { target: { value: 'Mine' } });

    fireEvent.click(screen.getByRole('button', { name: 'Back to subagents' }));
    expect(await screen.findByText('Leave without saving?')).toBeInTheDocument();
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Stay' }));
    expect(where()).toBe('/agents/postgis');
    expect(screen.getByLabelText('When to use it')).toHaveValue('Mine');

    fireEvent.click(screen.getByRole('link', { name: 'Teams' }));
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Leave' }));
    await waitFor(() => expect(where()).toBe('/teams'));
  });

  it('leaves without asking when nothing changed', async () => {
    renderPage('/agents/postgis');
    await screen.findByLabelText('Name');
    fireEvent.click(screen.getByRole('button', { name: 'Back to subagents' }));
    await waitFor(() => expect(where()).toBe('/agents'));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('keeps them for the next editor when the window moves away without asking, and Discard drops them', async () => {
    renderPage('/agents/postgis');
    fireEvent.change(await screen.findByLabelText('When to use it'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Go to a chat' }));
    expect(await screen.findByText('A chat')).toBeInTheDocument();

    fireEvent.click(screen.getByRole('button', { name: 'Come back to postgis' }));
    expect(await screen.findByText('Your unsaved changes from before are back.')).toBeInTheDocument();
    expect(screen.getByLabelText('When to use it')).toHaveValue('Mine');
    fireEvent.click(within(document.querySelector('[data-agent-restored-draft]') as HTMLElement).getByRole('button', { name: 'Discard changes' }));
    expect(screen.getByLabelText('When to use it')).toHaveValue('Does postgis work');
  });

  it('drops a kept draft when the file changed since, rather than lay it over another text', async () => {
    renderPage('/agents/postgis');
    fireEvent.change(await screen.findByLabelText('When to use it'), { target: { value: 'Mine' } });
    fireEvent.click(screen.getByRole('button', { name: 'Go to a chat' }));
    await screen.findByText('A chat');
    store = store.map(agent => (agent.name === 'postgis' ? { ...agent, description: 'Theirs', sha256: 'sha-other' } : agent));
    await act(async () => { fireEvent.click(screen.getByRole('button', { name: 'Come back to postgis' })); });
    await waitFor(() => expect(screen.getByLabelText('When to use it')).toHaveValue('Theirs'));
    expect(document.querySelector('[data-agent-restored-draft]')).toBeNull();
  });
});

describe('a draft with the model, on a new agent', () => {
  const DRAFT: NativeAgentDraft = {
    name: 'tile-checker', description: 'Checks map tiles', instructions: 'Look at every tile.', tools: ['read_file'], readOnly: true,
  };
  const describeIt = () => {
    fireEvent.change(screen.getByLabelText('Describe it in a sentence or two'), { target: { value: 'Checks tiles for gaps' } });
    fireEvent.click(screen.getByRole('button', { name: 'Draft' }));
  };

  it('fills the empty fields, the offered name and the tools, saving nothing', async () => {
    agentDraft = DRAFT;
    renderPage('/agents', { newAgent: true });
    await screen.findByLabelText('Name');
    describeIt();
    expect(await screen.findByText('The fields are filled from the draft. Read them, change what you like, then save.')).toBeInTheDocument();
    expect(bridge.send).toHaveBeenCalledWith(MessageType.WRITE_NATIVE_AGENT_DRAFT, { text: 'Checks tiles for gaps' }, { timeout: DRAFT_TIMEOUT_MS });
    expect(screen.getByLabelText('Name')).toHaveValue('tile-checker');
    expect(screen.getByLabelText('When to use it')).toHaveValue('Checks map tiles');
    expect(screen.getByLabelText('Instructions')).toHaveValue('Look at every tile.');
    expect(screen.getByRole('radio', { name: 'Only these' })).toBeChecked();
    expect(screen.getByText('read_file')).toBeInTheDocument();
    expect(screen.getByRole('checkbox', { name: 'Read only' })).toBeChecked();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(sent(MessageType.CREATE_NATIVE_AGENT)).toEqual([]);
  });

  it('keeps every tool when the draft names none', async () => {
    agentDraft = { ...DRAFT, tools: null };
    renderPage('/agents', { newAgent: true });
    await screen.findByLabelText('Name');
    describeIt();
    await screen.findByText('The fields are filled from the draft. Read them, change what you like, then save.');
    expect(screen.getByRole('radio', { name: 'Every tool the task has' })).toBeChecked();
  });

  it('asks before replacing fields the user wrote; Keep mine still fills the empty ones and keeps the name typed', async () => {
    agentDraft = DRAFT;
    renderPage('/agents', { newAgent: true });
    fireEvent.change(await screen.findByLabelText('Name'), { target: { value: 'mine' } });
    fireEvent.change(screen.getByLabelText('When to use it'), { target: { value: 'My words' } });
    describeIt();
    expect(await screen.findByText('Replace what you wrote?')).toBeInTheDocument();
    expect(dialog()).toHaveTextContent('The draft has its own When to use it.');
    fireEvent.click(within(dialog()).getByRole('button', { name: 'Keep mine' }));
    await waitFor(() => expect(screen.getByLabelText('Instructions')).toHaveValue('Look at every tile.'));
    expect(screen.getByLabelText('When to use it')).toHaveValue('My words');
    expect(screen.getByLabelText('Name')).toHaveValue('mine');

    describeIt();
    fireEvent.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Replace' }));
    await waitFor(() => expect(screen.getByLabelText('When to use it')).toHaveValue('Checks map tiles'));
  });

  it("shows the core's refusal under the box and fills nothing", async () => {
    agentDraft = new Error('The model did not answer in time.');
    renderPage('/agents', { newAgent: true });
    await screen.findByLabelText('Name');
    describeIt();
    expect(await screen.findByText('The model did not answer in time.')).toHaveAttribute('data-draft-error');
    expect(screen.getByLabelText('When to use it')).toHaveValue('');
  });

  it('shows that it is working, and Cancel ignores the answer that comes late', async () => {
    let answer: (draft: NativeAgentDraft) => void = () => {};
    agentDraft = new Promise<NativeAgentDraft>((resolve) => { answer = resolve; });
    renderPage('/agents', { newAgent: true });
    await screen.findByLabelText('Name');
    describeIt();
    expect(await screen.findByText('The model is writing a draft...')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await act(async () => { answer(DRAFT); });
    expect(screen.getByLabelText('When to use it')).toHaveValue('');
    expect(screen.getByLabelText('Name')).toHaveValue('new-agent');
  });

  it('is offered only on a new agent', async () => {
    renderPage('/agents/postgis');
    await screen.findByLabelText('Name');
    expect(document.querySelector('[data-draft-box]')).toBeNull();
  });
});
