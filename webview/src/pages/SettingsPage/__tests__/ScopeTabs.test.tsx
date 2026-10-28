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
let workingDirectory: string | undefined = '/project';

vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ scope, setScope }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({ useClaudeSettings: () => ({ setScope: setClaudeScope }) }));
vi.mock('@/contexts/WorkingDirContext', () => ({ useWorkingDir: () => ({ workingDirectory }) }));

import { ScopeTabs } from '../ScopeTabs';

beforeEach(() => {
  setScope.mockReset();
  setClaudeScope.mockReset();
  scope = 'global';
  workingDirectory = '/project';
});

describe('ScopeTabs', () => {
  it('is one named group of two toggle buttons, the current scope pressed', () => {
    render(<ScopeTabs />);

    const group = screen.getByRole('group', { name: 'Where changes apply' });
    expect(group).toContainElement(screen.getByRole('button', { name: 'All projects' }));
    expect(screen.getByRole('button', { name: 'All projects' })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.getByRole('button', { name: 'This project' })).toHaveAttribute('aria-pressed', 'false');
  });

  it('switches both settings stores together', () => {
    render(<ScopeTabs />);

    fireEvent.click(screen.getByRole('button', { name: 'This project' }));

    expect(setScope).toHaveBeenCalledWith('project');
    expect(setClaudeScope).toHaveBeenCalledWith('project');
  });

  it('cannot pick the project scope without a project, and says why', () => {
    workingDirectory = undefined;
    render(<ScopeTabs />);

    const project = screen.getByRole('button', { name: 'This project' });
    expect(project).toBeDisabled();
    expect(project).toHaveAttribute('title', 'Open a project to use project settings');
  });
});
