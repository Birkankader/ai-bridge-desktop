import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { i18n } from '@/i18n';
import { WebToolsRow } from '../WebToolsRow';
import { ComputerUseRow } from '../ComputerUseRow';
import { ComputerUseFullControlRow } from '../ComputerUseFullControlRow';
import { ComputerUseLowEffortRow } from '../ComputerUseLowEffortRow';
import { CommandSandboxRow } from '../CommandSandboxRow';

const state = vi.hoisted(() => ({
  scope: 'global' as 'global' | 'project',
  scopeSettings: {} as Record<string, unknown>,
  settings: {} as Record<string, unknown>,
  updateSetting: vi.fn(),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    scope: state.scope,
    scopeSettings: state.scopeSettings,
    settings: state.settings,
    updateSetting: state.updateSetting,
  }),
}));
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => false }));
afterEach(() => {
  cleanup();
  state.updateSetting.mockClear();
});

describe('CLI-only settings under the built-in agent', () => {
  it('disables web tools with an explanation', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'native' };
    state.settings = { harness: 'native' };
    render(<WebToolsRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByText(i18n.t('native.cliOnlySetting', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('keeps computer use editable on the global tab, the only place the built-in agent reads it', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'native' };
    state.settings = { harness: 'native' };
    render(<ComputerUseRow />);
    const toggle = screen.getByRole('switch');
    expect(toggle).toBeEnabled();
    expect(toggle).toBeChecked();
    fireEvent.click(toggle);
    expect(state.updateSetting).toHaveBeenCalledWith('computerUse', false);
    expect(screen.getByText(i18n.t('general.computerUse.description', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('leaves them editable for Claude Code', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'claude' };
    state.settings = { harness: 'claude' };
    render(<><WebToolsRow /><ComputerUseRow /></>);
    const switches = screen.getAllByRole('switch');
    for (const toggle of switches) expect(toggle).toBeEnabled();
    expect(screen.queryByText(i18n.t('native.cliOnlySetting', { ns: 'settings' }))).not.toBeInTheDocument();
  });

  it('follows the inherited native harness in project scope without a project override', () => {
    state.scope = 'project';
    state.scopeSettings = {};
    state.settings = { harness: 'native' };
    render(<><WebToolsRow /><ComputerUseRow /></>);
    for (const toggle of screen.getAllByRole('switch')) expect(toggle).toBeDisabled();
    expect(screen.getByText(i18n.t('native.cliOnlySetting', { ns: 'settings' }))).toBeInTheDocument();
    expect(screen.getByText(i18n.t('native.computerUseGlobalOnly', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('respects an explicit project override back to Claude Code or an ACP harness', () => {
    for (const harness of ['claude', 'opencode']) {
      state.scope = 'project';
      state.scopeSettings = { harness };
      state.settings = { harness };
      render(<><WebToolsRow /><ComputerUseRow /></>);
      for (const toggle of screen.getAllByRole('switch')) expect(toggle).toBeEnabled();
      cleanup();
    }
  });

  it("keeps the global tab on the global file's own harness", () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'claude' };
    // The project overrides the key to native; that must not lock the global tab.
    state.settings = { harness: 'native' };
    render(<><WebToolsRow /><ComputerUseRow /></>);
    for (const toggle of screen.getAllByRole('switch')) expect(toggle).toBeEnabled();
  });

  it('hands the computer over only on the global tab, with computer use on, under the built-in agent', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'native', computerUse: true };
    state.settings = { harness: 'native', computerUse: true };
    render(<ComputerUseFullControlRow />);
    expect(screen.getByRole('switch')).toBeChecked();
    fireEvent.click(screen.getByRole('switch'));
    expect(state.updateSetting).toHaveBeenCalledWith('computerUseFullControl', false);
    expect(screen.getByText(i18n.t('general.computerUseFullControl.description', { ns: 'settings' }))).toBeInTheDocument();
    cleanup();

    state.scopeSettings = { harness: 'native', computerUse: false };
    render(<ComputerUseFullControlRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    cleanup();

    state.scope = 'project';
    state.scopeSettings = { computerUse: true };
    render(<ComputerUseFullControlRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByText(i18n.t('native.computerUseGlobalOnly', { ns: 'settings' }))).toBeInTheDocument();
    cleanup();

    state.scope = 'global';
    state.scopeSettings = { harness: 'claude', computerUse: true };
    render(<ComputerUseFullControlRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByText(i18n.t('general.computerUseFullControl.builtInOnly', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('keeps the thinking on screen steps as it is when its switch is turned off', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'native', computerUse: true };
    state.settings = { harness: 'native', computerUse: true };
    render(<ComputerUseLowEffortRow />);
    expect(screen.getByRole('switch')).toBeChecked();
    fireEvent.click(screen.getByRole('switch'));
    expect(state.updateSetting).toHaveBeenCalledWith('computerUseLowEffort', false);
    cleanup();

    state.scope = 'project';
    state.scopeSettings = { computerUse: true };
    render(<ComputerUseLowEffortRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByText(i18n.t('native.computerUseGlobalOnly', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('turns the command sandbox on only on the global tab, under the built-in agent', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'native' };
    state.settings = { harness: 'native' };
    render(<CommandSandboxRow />);
    const toggle = screen.getByRole('switch');
    expect(toggle).not.toBeChecked();
    expect(screen.getByText(i18n.t('general.commandSandbox.off', { ns: 'settings' }))).toBeInTheDocument();
    fireEvent.click(toggle);
    expect(state.updateSetting).toHaveBeenCalledWith('commandSandbox', true);
    cleanup();

    state.scopeSettings = { harness: 'native', commandSandbox: true };
    render(<CommandSandboxRow />);
    expect(screen.getByRole('switch')).toBeChecked();
    expect(screen.getByText(i18n.t('general.commandSandbox.description', { ns: 'settings' }))).toBeInTheDocument();
    cleanup();

    state.scope = 'project';
    state.scopeSettings = {};
    render(<CommandSandboxRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByText(i18n.t('native.computerUseGlobalOnly', { ns: 'settings' }))).toBeInTheDocument();
    cleanup();

    state.scope = 'global';
    state.scopeSettings = { harness: 'claude' };
    render(<CommandSandboxRow />);
    expect(screen.getByRole('switch')).toBeDisabled();
    expect(screen.getByText(i18n.t('general.commandSandbox.builtInOnly', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('saves the toggle in the selected scope', () => {
    state.scope = 'project';
    state.scopeSettings = { harness: 'claude' };
    state.settings = { harness: 'claude' };
    render(<WebToolsRow />);
    fireEvent.click(screen.getByRole('switch'));
    expect(state.updateSetting).toHaveBeenCalledWith('webTools', true);
  });
});
