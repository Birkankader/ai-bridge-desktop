/**
 * The scope switch (all projects / this project) is one segmented control: a
 * choice between two views of the same page, which the Odak settings draw as a
 * single group rather than two tabs.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';

const setScope = vi.fn();
const setClaudeScope = vi.fn();
let scope: 'global' | 'project' = 'global';
let workingDirectory: string | undefined = '/work/acme-web';
let chatWithoutFolder = false;

vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ scope, setScope, chatWithoutFolder }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ setScope: setClaudeScope }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory }) }));

import { ScopeTabs } from '../ScopeTabs';

beforeEach(() => {
  setScope.mockReset();
  setClaudeScope.mockReset();
  scope = 'global';
  workingDirectory = '/work/acme-web';
  chatWithoutFolder = false;
});

describe('ScopeTabs', () => {
  it('is one named row of two tabs, the current scope chosen', () => {
    render(<ScopeTabs />);

    const row = screen.getByRole('tablist', { name: 'Where changes apply' });
    expect(row).toContainElement(screen.getByRole('tab', { name: 'All projects' }));
    expect(screen.getByRole('tab', { name: 'All projects' })).toHaveAttribute('aria-selected', 'true');
    // The project is named: nothing else on a settings page says which one it is.
    const project = screen.getByRole('tab', { name: 'This project: acme-web' });
    expect(project).toHaveAttribute('aria-selected', 'false');
    expect(project).toHaveAttribute('title', '/work/acme-web');
  });

  it('switches both settings stores together', () => {
    render(<ScopeTabs />);

    fireEvent.click(screen.getByRole('tab', { name: 'This project: acme-web' }));

    expect(setScope).toHaveBeenCalledWith('project');
    expect(setClaudeScope).toHaveBeenCalledWith('project');
  });

  it('cannot pick the project scope without a project, and says why', () => {
    workingDirectory = undefined;
    render(<ScopeTabs />);

    const project = screen.getByRole('tab', { name: 'This project' });
    expect(project).toBeDisabled();
    expect(project).toHaveAttribute('title', 'Open a project to use project settings');
  });

  it('takes the folder of the chats without a project for no project', () => {
    workingDirectory = '/home/acme/.ai-bridge/chats';
    chatWithoutFolder = true;
    render(<ScopeTabs />);
    expect(screen.getByRole('tab', { name: 'This project' })).toBeDisabled();
  });
});
