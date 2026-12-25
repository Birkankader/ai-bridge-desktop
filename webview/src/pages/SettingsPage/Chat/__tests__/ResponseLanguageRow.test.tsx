import { beforeEach, describe, expect, it, vi } from 'vitest';
import { render, screen } from '@testing-library/react';

const state = vi.hoisted(() => ({
  scope: 'global' as 'global' | 'project',
  harness: 'native',
  settings: {} as Record<string, unknown>,
  scopeSettings: {} as Record<string, unknown>,
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ settings: { harness: state.harness } }) }));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettings: () => ({ scope: state.scope, settings: state.settings, scopeSettings: state.scopeSettings, updateSetting: vi.fn() }),
}));
// The project names a language of its own.
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => state.scope === 'global' }));

import { ResponseLanguageRow } from '../ResponseLanguageRow';

const field = () => screen.getByRole('textbox', { name: 'Response language' });
const LOCK = 'The project overrides this. Changing it here has no effect';

beforeEach(() => {
  state.scope = 'global';
  state.harness = 'native';
  state.settings = {};
  state.scopeSettings = {};
});

describe('ResponseLanguageRow', () => {
  it('is locked for all projects only while the project\'s agent reads the project\'s own language', () => {
    const builtIn = render(<ResponseLanguageRow />);
    expect(screen.queryAllByTitle(LOCK)).toHaveLength(0);
    builtIn.unmount();
    state.harness = 'claude';
    render(<ResponseLanguageRow />);
    expect(screen.queryAllByTitle(LOCK)).not.toHaveLength(0);
  });

  it('shows a project without a language of its own the one for all projects', () => {
    state.scope = 'project';
    state.harness = 'claude';
    state.settings = { language: 'English' };
    render(<ResponseLanguageRow />);
    expect(field()).toHaveValue('');
    expect(field()).toHaveAttribute('placeholder', 'English');
  });

  it('says on a project of the built-in agent whom the value is for', () => {
    state.scope = 'project';
    state.scopeSettings = { language: 'Deutsch' };
    state.settings = { language: 'Deutsch' };
    render(<ResponseLanguageRow />);
    expect(field()).toHaveValue('Deutsch');
    expect(screen.getByText(/^The language the other agents answer in here; AI Bridge takes its own from the All projects tab\.$/)).toBeInTheDocument();
  });
});
