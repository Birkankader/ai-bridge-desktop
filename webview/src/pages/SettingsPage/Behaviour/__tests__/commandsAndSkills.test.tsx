import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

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

const skills = {
  folder: 'C:\\Users\\someone\\.ai-bridge\\skills',
  skills: [
    { name: 'release', description: 'Tag and publish a release', enabled: true, problem: null },
    { name: 'broken', description: '', enabled: false, problem: 'frontmatter' },
  ],
  notice: null,
};

beforeEach(() => {
  bridge.isConnected = true;
  bridge.send.mockReset();
  bridge.send.mockImplementation(async (type: string) => {
    if (type === MessageType.GET_NATIVE_COMMANDS) return list;
    if (type === MessageType.OPEN_NATIVE_COMMANDS_FOLDER) return { status: 'ok', folder: list.folder };
    if (type === MessageType.GET_NATIVE_SKILLS) return skills;
    if (type === MessageType.SET_NATIVE_SKILL_ENABLED) {
      return { ...skills, skills: skills.skills.map(skill => ({ ...skill, enabled: false })) };
    }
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

  it('toggles one skill off and keeps a broken one disabled with its reason', async () => {
    render(<SkillsPanel />);
    expect(await screen.findByText('release')).toBeInTheDocument();
    expect(screen.getByText('Tag and publish a release')).toBeInTheDocument();
    // A skill's own wording: the command wording ("the frontmatter is not closed") would be wrong.
    expect(screen.getByText(i18n.t('skills.problem.frontmatter', { ns: 'settings' }))).toBeInTheDocument();
    expect(i18n.t('skills.problem.frontmatter', { ns: 'settings' })).toContain('SKILL.md needs a name and a description');
    const [release, broken] = screen.getAllByRole('switch');
    expect(release).toBeChecked();
    expect(broken).toBeDisabled();
    fireEvent.click(release);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_SKILL_ENABLED, { name: 'release', enabled: false }));
    await waitFor(() => expect(screen.getAllByRole('switch')[0]).not.toBeChecked());
  });

  it("says what a skill's options and bundled files change, and that allowed-tools approves nothing", async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_SKILLS) {
        return {
          folder: 'C:\\Users\\someone\\.ai-bridge\\skills',
          skills: [
            {
              name: 'release', description: 'Tag and publish a release', enabled: true, problem: null,
              modelInvocable: false, userInvocable: true, argumentHint: '<version>',
              allowedTools: ['Read', 'Bash(git tag:*)'], files: 3,
            },
            { name: 'helper', description: 'Used by the agent', enabled: true, problem: null, modelInvocable: true, userInvocable: false, files: 1 },
            { name: 'plain', description: 'Nothing special', enabled: true, problem: null, modelInvocable: true, userInvocable: true, argumentHint: null, allowedTools: [], files: 0 },
            { name: 'both', description: 'Turns both off', enabled: false, problem: 'invocation', modelInvocable: false, userInvocable: false },
          ],
          notice: null,
        };
      }
      throw new Error(`unexpected ${type}`);
    });
    render(<SkillsPanel />);
    expect(await screen.findByText('release')).toBeInTheDocument();
    expect(screen.getByText('Starts only with /release')).toBeInTheDocument();
    expect(screen.getByText('Arguments: <version>')).toBeInTheDocument();
    expect(screen.getByText('Suggests tools: Read, Bash(git tag:*) (never approved in advance)')).toBeInTheDocument();
    expect(screen.getByText('3 files in its folder')).toBeInTheDocument();
    // A long note is held to two lines and keeps its whole text on hover.
    expect(screen.getByText('Arguments: <version>')).toHaveClass('line-clamp-2');
    expect(screen.getByText('Arguments: <version>')).toHaveAttribute('title', 'Arguments: <version>');
    expect(screen.getByText('Only the agent uses it; no / command')).toBeInTheDocument();
    expect(screen.getByText('1 file in its folder')).toBeInTheDocument();
    // A skill with none of it shows only its description.
    expect(screen.getByText('Nothing special')).toBeInTheDocument();
    expect(screen.getAllByText(/in its folder/)).toHaveLength(2);
    // Turning both off is a problem: the reason and the description, and no switch to flip.
    expect(screen.getByText(i18n.t('skills.problem.invocation', { ns: 'settings' }))).toBeInTheDocument();
    expect(screen.getByText('Turns both off')).toBeInTheDocument();
    expect(screen.getAllByRole('switch')[3]).toBeDisabled();
  });

  it('toggles one agent file off and keeps a broken one disabled with its reason', async () => {
    const agents = {
      folder: 'C:\\Users\\someone\\.ai-bridge\\agents',
      agents: [
        { name: 'reviewer', description: 'Reviews a diff', enabled: true, problem: null, readOnly: true, tools: ['read_file', 'search_files'] },
        { name: 'broken', description: '', enabled: false, problem: 'frontmatter', readOnly: false, tools: null },
      ],
      notice: null,
    };
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_AGENTS) return agents;
      if (type === MessageType.SET_NATIVE_AGENT_ENABLED) {
        return { ...agents, agents: agents.agents.map(agent => ({ ...agent, enabled: false })) };
      }
      throw new Error(`unexpected ${type}`);
    });
    render(<AgentsPanel />);
    expect(await screen.findByText('reviewer')).toBeInTheDocument();
    expect(screen.getByText('Reviews a diff')).toBeInTheDocument();
    expect(screen.getByText('read_file, search_files')).toBeInTheDocument();
    expect(screen.getByText('Read-only: it runs in plan mode')).toBeInTheDocument();
    expect(screen.getByText(i18n.t('agents.problem.frontmatter', { ns: 'settings' }))).toBeInTheDocument();
    const [reviewer, broken] = screen.getAllByRole('switch');
    expect(reviewer).toBeChecked();
    expect(broken).toBeDisabled();
    fireEvent.click(reviewer);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_AGENT_ENABLED, { name: 'reviewer', enabled: false }));
    await waitFor(() => expect(screen.getAllByRole('switch')[0]).not.toBeChecked());
  });

  it('says which agents come with the app', async () => {
    bridge.send.mockImplementation(async (type: string) => {
      if (type === MessageType.GET_NATIVE_AGENTS) {
        return {
          folder: 'C:\\Users\\someone\\.ai-bridge\\agents',
          agents: [
            { name: 'reviewer', description: 'Reviews a diff', enabled: true, problem: null, readOnly: false, tools: null, bundled: false },
            { name: 'gis-crs-reviewer', description: 'Reviews CRS handling', enabled: true, problem: null, readOnly: true, tools: null, bundled: true },
          ],
          notice: null,
        };
      }
      throw new Error(`unexpected ${type}`);
    });
    render(<AgentsPanel />);
    expect(await screen.findByText('gis-crs-reviewer')).toBeInTheDocument();
    // Only the app's own agent carries the line.
    expect(screen.getAllByText(i18n.t('agents.bundled', { ns: 'settings' }))).toHaveLength(1);
    expect(screen.getAllByRole('switch')[1]).toBeChecked();
  });

  it('requests nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<><CommandsPanel /><SkillsPanel /></>);
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('has words for every reason a skill can show, not a raw key', async () => {
    render(<SkillsPanel />);
    await screen.findByText('release');
    for (const code of ['name', 'not_a_folder', 'unreadable', 'symlink', 'not_utf8', 'too_large', 'frontmatter', 'invocation']) {
      const key = `skills.problem.${code}`;
      // An untranslated key renders as itself.
      expect(i18n.t(`settings:${key}`)).not.toBe(key);
    }
  });
});
