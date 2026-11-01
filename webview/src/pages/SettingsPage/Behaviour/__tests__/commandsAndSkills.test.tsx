import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';

const bridge = vi.hoisted(() => ({ send: vi.fn(), isConnected: true }));
vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));

import { CommandsPanel } from '../CommandsPanel';
import { SkillsPanel } from '../SkillsPanel';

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
    expect(screen.getByText(
      'SKILL.md needs a name and a description in its frontmatter, and the name must match the folder.',
    )).toBeInTheDocument();
    const [release, broken] = screen.getAllByRole('switch');
    expect(release).toBeChecked();
    expect(broken).toBeDisabled();
    fireEvent.click(release);
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(
      MessageType.SET_NATIVE_SKILL_ENABLED, { name: 'release', enabled: false }));
    await waitFor(() => expect(screen.getAllByRole('switch')[0]).not.toBeChecked());
  });

  it('requests nothing until the bridge is connected', () => {
    bridge.isConnected = false;
    render(<><CommandsPanel /><SkillsPanel /></>);
    expect(bridge.send).not.toHaveBeenCalled();
  });

  it('has words for every reason a skill can show, not a raw key', async () => {
    render(<SkillsPanel />);
    await screen.findByText('release');
    for (const code of ['name', 'not_a_folder', 'unreadable', 'symlink', 'not_utf8', 'too_large', 'frontmatter']) {
      const key = `skills.problem.${code}`;
      // An untranslated key renders as itself.
      expect(i18n.t(`settings:${key}`)).not.toBe(key);
    }
  });
});
