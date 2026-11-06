import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom';
import { i18n } from '@/i18n';
import { MessageType, type NativeSkill, type NativeSkillDetail, type NativeSkillList } from '@/shared';

const bridge = vi.hoisted(() => ({
  send: vi.fn(),
  pushes: new Map<string, () => void>(),
  subscribe: vi.fn(),
  isConnected: true,
}));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/hooks/useStartTeamChat', () => ({ useStartTeamChat: () => ({ block: null, start: vi.fn() }) }));
vi.mock('@/hooks/useStartSkillChat', () => ({ useStartSkillChat: () => ({ block: null, start: vi.fn() }) }));
vi.mock('@/utils/openSettingsAt', () => ({ openSettingsAt: vi.fn() }));

import { DIALOG_REQUEST_TIMEOUT_MS } from '@/api/bridge/Bridge';
import { TeamsPage } from '../TeamsPage';
import { resetEditorMemories } from '../editorMemory';
import { createSkillsCore, renderSkills, sentOf, skill, textFile, where, type SkillsCore } from './skillsCore';

let skills: NativeSkill[] = [];
let budget: NativeSkillList['budget'];

const list = (): NativeSkillList => ({ folder: 'C:\\Users\\someone\\.ai-bridge\\skills', skills, notice: null, budget });

const detailOf = (name: string): NativeSkillDetail => ({
  name, source: 'user', plugin: null, editable: true, path: `C:\\Users\\someone\\.ai-bridge\\skills\\${name}`,
  description: 'Tag and publish a release', instructions: 'Tag it.', modelInvocable: false, userInvocable: true,
  argumentHint: '<version>', allowedTools: ['Read'], problem: null, enabled: true,
  text: '---\nname: release\ndescription: Tag and publish a release\n---\nTag it.', sha256: 'sha-1', replaces: null,
  files: [{ path: 'references/steps.md', bytes: 10, text: true, tooLarge: false, sha256: 'f' }],
  limits: { files: 64, depth: 4, fileBytes: 65536, skillBytes: 65536 },
});

beforeEach(() => {
  skills = [
    { name: 'release', description: 'Tag and publish a release', enabled: true, problem: null, source: 'user' },
    { name: 'broken', description: '', enabled: false, problem: 'frontmatter', source: 'user' },
  ];
  budget = undefined;
  bridge.isConnected = true;
  bridge.pushes.clear();
  bridge.subscribe.mockReset();
  bridge.subscribe.mockImplementation((type: string, handler: () => void) => {
    bridge.pushes.set(type, handler);
    return () => bridge.pushes.delete(type);
  });
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string, payload: Record<string, unknown> = {}) => {
    if (type === MessageType.GET_NATIVE_SKILLS) return list();
    if (type === MessageType.SET_NATIVE_SKILL_ENABLED) {
      skills = skills.map(skill => (skill.name === payload.name ? { ...skill, enabled: payload.enabled as boolean } : skill));
      return list();
    }
    if (type === MessageType.GET_NATIVE_SKILL) return detailOf(payload.name as string);
    throw new Error(`unexpected ${type}`);
  });
});

afterEach(cleanup);

function Where() {
  return <p data-testid="where">{useLocation().pathname}</p>;
}

function renderPage(path = '/skills') {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Where />
      <Routes>
        <Route path="/skills/*" element={<TeamsPage />} />
      </Routes>
    </MemoryRouter>,
  );
}

const card = (name: string) => document.querySelector(`[data-skill="${name}"]`) as HTMLElement;

describe('the Skills tab', () => {
  it('lists each skill by its / command with its switch, and keeps a broken one off with its reason', async () => {
    renderPage();
    expect(await screen.findByRole('heading', { level: 2, name: '/release' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Skills' })).toHaveAttribute('aria-current', 'page');
    expect(within(card('release')).getByText('Yours')).toBeInTheDocument();
    expect(within(card('release')).getByText('Tag and publish a release')).toBeInTheDocument();
    // A skill's own wording: the command wording ("the frontmatter is not closed") would be wrong.
    expect(within(card('broken')).getByText(i18n.t('teams:skills.problem.frontmatter'))).toBeInTheDocument();
    expect(i18n.t('teams:skills.problem.frontmatter')).toContain('SKILL.md needs a name and a description');
    expect(screen.getByRole('switch', { name: 'Use release' })).toBeChecked();
    expect(screen.getByRole('switch', { name: 'Use broken' })).toBeDisabled();

    fireEvent.click(screen.getByRole('switch', { name: 'Use release' }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.SET_NATIVE_SKILL_ENABLED, { name: 'release', enabled: false }));
    await waitFor(() => expect(screen.getByRole('switch', { name: 'Use release' })).not.toBeChecked());
  });

  it("says what a skill's options and bundled files change, and that allowed-tools approves nothing", async () => {
    skills = [
      {
        name: 'release', description: 'Tag and publish a release', enabled: true, problem: null,
        modelInvocable: false, userInvocable: true, argumentHint: '<version>', allowedTools: ['Read', 'Bash(git tag:*)'], files: 3,
      },
      { name: 'helper', description: 'Used by the agent', enabled: true, problem: null, modelInvocable: true, userInvocable: false, files: 1 },
      { name: 'plain', description: 'Nothing special', enabled: true, problem: null, modelInvocable: true, userInvocable: true, argumentHint: null, allowedTools: [], files: 0 },
      { name: 'both', description: 'Turns both off', enabled: false, problem: 'invocation', modelInvocable: false, userInvocable: false },
      { name: 'gis-review', description: 'Reviews GIS work', enabled: true, problem: null, bundled: true },
      { name: 'tiles', description: 'Cuts tiles', enabled: true, problem: null, source: 'plugin', plugin: 'gis-kit', overBudget: true },
    ];
    renderPage();
    expect(await screen.findByText('Starts only with /release')).toBeInTheDocument();
    expect(screen.getByText('Arguments: <version>')).toBeInTheDocument();
    expect(screen.getByText('Suggests tools: Read, Bash(git tag:*) (never approved in advance)')).toBeInTheDocument();
    expect(screen.getByText('3 files in its folder')).toBeInTheDocument();
    // A long note is held to two lines and keeps its whole text on hover.
    expect(screen.getByText('Arguments: <version>')).toHaveClass('line-clamp-2');
    expect(screen.getByText('Arguments: <version>')).toHaveAttribute('title', 'Arguments: <version>');
    // Only the agent starts it: no / in its name.
    expect(screen.getByRole('heading', { level: 2, name: 'helper' })).toBeInTheDocument();
    expect(screen.getByText('Only the agent uses it; no / command')).toBeInTheDocument();
    expect(screen.getByText('1 file in its folder')).toBeInTheDocument();
    expect(within(card('plain')).getByText('Nothing special')).toBeInTheDocument();
    expect(screen.getAllByText(/in its folder/)).toHaveLength(2);
    // Turning both off is a problem: the reason and the description, and no switch to flip.
    expect(within(card('both')).getByText(i18n.t('teams:skills.problem.invocation'))).toBeInTheDocument();
    expect(within(card('both')).getByText('Turns both off')).toBeInTheDocument();
    expect(screen.getByRole('switch', { name: 'Use both' })).toBeDisabled();
    // Where each comes from, and one the budget left out.
    expect(within(card('gis-review')).getByText('Comes with the app, for every agent')).toBeInTheDocument();
    expect(within(card('tiles')).getByText('From the plugin gis-kit')).toBeInTheDocument();
    expect(within(card('tiles')).getByText('Not offered now: the skills budget is used up.')).toBeInTheDocument();
  });

  it('has words for every reason a skill can show, in every language, not a raw key', () => {
    for (const language of ['ar', 'de', 'en', 'es', 'fa', 'fr', 'pt', 'ru', 'tr']) {
      for (const code of ['name', 'not_a_folder', 'unreadable', 'symlink', 'not_utf8', 'too_large', 'frontmatter', 'invocation']) {
        const key = `skills.problem.${code}`;
        // An untranslated key renders as itself.
        expect(i18n.getResource(language, 'teams', key), `${language} ${key}`).toEqual(expect.any(String));
      }
      for (const code of ['name', 'unreadable', 'symlink', 'not_utf8', 'too_large', 'frontmatter']) {
        expect(i18n.getResource(language, 'teams', `agents.problem.${code}`), `${language} agents.problem.${code}`).toEqual(expect.any(String));
      }
    }
  });

  it('shows how much of the budget the enabled skills use', async () => {
    budget = { used: 1536, max: 8192 };
    renderPage();
    expect(await screen.findByText("The enabled skills use 1.5 of 8 KiB of the list in every chat's prompt.")).toBeInTheDocument();
  });

  it('says where a skill comes from when there are none', async () => {
    skills = [];
    renderPage();
    expect(await screen.findByText('No skills yet')).toBeInTheDocument();
    expect(document.querySelector('[data-skills-empty]')).toHaveTextContent(/SKILL\.md/);
  });

  it('reads the list again when the core says it changed', async () => {
    renderPage();
    await screen.findByRole('heading', { level: 2, name: '/release' });
    skills = [...skills, { name: 'lint', description: 'Lints', enabled: true, problem: null }];
    await act(async () => { bridge.pushes.get(MessageType.NATIVE_SKILLS_UPDATED)?.(); });
    expect(await screen.findByRole('heading', { level: 2, name: '/lint' })).toBeInTheDocument();
  });

  it('opens a skill of yours with Edit, a broken one with Fix, and goes back', async () => {
    renderPage();
    await screen.findByRole('heading', { level: 2, name: '/release' });
    expect(within(card('broken')).getByRole('button', { name: 'Fix' })).toBeInTheDocument();
    fireEvent.click(within(card('release')).getByRole('button', { name: 'Edit' }));
    expect(screen.getByTestId('where')).toHaveTextContent('/skills/release');
    expect(await screen.findByLabelText('Name')).toHaveValue('release');
    expect(bridge.send).toHaveBeenCalledWith(MessageType.GET_NATIVE_SKILL, { name: 'release' });
    fireEvent.click(screen.getByRole('button', { name: 'Back to skills' }));
    await waitFor(() => expect(screen.getByTestId('where')).toHaveTextContent(/^\/skills$/));
  });
});

describe('the actions of the Skills list', () => {
  let core: SkillsCore;
  const sent = sentOf(bridge);
  const more = (name: string) => fireEvent.click(screen.getByRole('button', { name: `More actions for ${name}` }));

  beforeEach(() => {
    resetEditorMemories();
    core = createSkillsCore(bridge);
    core.skills = [
      skill('release', { files: [textFile('references/steps.md', '1. Tag')] }),
      skill('gis-review', { source: 'app', editable: false, path: null }),
    ];
    core.contents = { release: { 'references/steps.md': '1. Tag' } };
  });

  afterEach(() => resetEditorMemories());

  it('opens a new skill from New skill, also when there are none', async () => {
    renderSkills();
    fireEvent.click(await screen.findByRole('button', { name: 'New skill' }));
    expect(where()).toBe('/skills');
    expect(await screen.findByRole('heading', { level: 2, name: 'New skill' })).toBeInTheDocument();
    cleanup();
    core.skills = [];
    renderSkills();
    const empty = await screen.findByText('No skills yet');
    fireEvent.click(within(empty.closest('[data-skills-empty]') as HTMLElement).getByRole('button', { name: 'New skill' }));
    expect(await screen.findByLabelText('Name')).toHaveValue('new-skill');
  });

  it('imports a skill folder through the dialog on the computer, opens it, and says what it left out', async () => {
    const imported = skill('tiles');
    core.importAnswer = {
      skill: imported,
      skipped: [{ path: '.git/config', reason: 'not_copied' }, { path: 'a/b/c/d/e/f.md', reason: 'depth' }],
    };
    renderSkills();
    fireEvent.click(await screen.findByRole('button', { name: 'Import skill folder…' }));
    await waitFor(() => expect(where()).toBe('/skills/tiles'));
    expect(bridge.send).toHaveBeenCalledWith(MessageType.IMPORT_NATIVE_SKILL, {}, { timeout: DIALOG_REQUEST_TIMEOUT_MS });
    expect(await screen.findByText(
      'Skill imported. 2 items were left out: .git/config (not part of a skill), a/b/c/d/e/f.md (too many folders deep).',
    )).toBeInTheDocument();
    expect(screen.getByLabelText('Name')).toHaveValue('tiles');
  });

  it('stays on the list when the import dialog is closed', async () => {
    renderSkills();
    fireEvent.click(await screen.findByRole('button', { name: 'Import skill folder…' }));
    await waitFor(() => expect(sent(MessageType.IMPORT_NATIVE_SKILL)).toHaveLength(1));
    expect(where()).toBe('/skills');
    expect(document.querySelector('[data-skills-error]')).toBeNull();
  });

  it('saves a copy at once under a free name with its text files, and stays on the list', async () => {
    renderSkills();
    await screen.findByRole('heading', { level: 2, name: '/release' });
    more('release');
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Duplicate' }));
    expect(await screen.findByRole('heading', { level: 2, name: '/release-copy' })).toBeInTheDocument();
    expect(where()).toBe('/skills');
    expect(sent(MessageType.UPDATE_NATIVE_SKILL_FILE)).toEqual([{ name: 'release-copy', path: 'references/steps.md', content: '1. Tag' }]);
  });

  it('offers Delete only for a skill of your own, and asks first, listing its files', async () => {
    renderSkills();
    await screen.findByRole('heading', { level: 2, name: '/release' });
    const base = core.skills[0].sha256;
    more('gis-review');
    expect(await screen.findByRole('menuitem', { name: 'Duplicate' })).toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: 'Delete' })).toBeNull();
    // The same button closes its menu.
    more('gis-review');
    await waitFor(() => expect(screen.queryByRole('menuitem', { name: 'Duplicate' })).toBeNull());

    more('release');
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Delete' }));
    expect(await screen.findByText('Delete the skill release?')).toBeInTheDocument();
    expect(screen.getByRole('dialog')).toHaveTextContent('• ⁨references/steps.md⁩');
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }));
    await waitFor(() => expect(screen.queryByRole('heading', { level: 2, name: '/release' })).toBeNull());
    expect(sent(MessageType.DELETE_NATIVE_SKILL)).toEqual([{ name: 'release', baseDigest: base }]);
  });

  it('says which files a copy left out, above the list', async () => {
    core.skills[0] = {
      ...core.skills[0],
      files: [...core.skills[0].files, { path: 'scripts/tool.bin', bytes: 2048, text: false, tooLarge: false, sha256: 'bin' }],
    };
    renderSkills();
    await screen.findByRole('heading', { level: 2, name: '/release' });
    more('release');
    fireEvent.click(await screen.findByRole('menuitem', { name: 'Duplicate' }));
    expect(await screen.findByText(
      'release-copy is saved, but 1 file was not copied because the app does not open it: scripts/tool.bin.',
    )).toHaveAttribute('data-skills-notice');
  });
});
