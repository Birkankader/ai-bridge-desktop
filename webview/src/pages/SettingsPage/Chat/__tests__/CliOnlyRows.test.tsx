import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { i18n } from '@/i18n';
import { chooseValue } from '@/components/Select/__tests__/choose';
import { WebToolsRow } from '../WebToolsRow';
import { ComputerUseRow } from '../ComputerUseRow';
import { ComputerUseFullControlRow } from '../ComputerUseFullControlRow';
import { ComputerUseLowEffortRow } from '../ComputerUseLowEffortRow';
import { CommandSandboxRow } from '../CommandSandboxRow';

const state = vi.hoisted(() => ({
  scope: 'global' as 'global' | 'project',
  scopeSettings: {} as Record<string, unknown>,
  settings: {} as Record<string, unknown>,
  overridden: false,
  updateSetting: vi.fn(),
  save: vi.fn(async () => {}),
  reset: vi.fn(async () => {}),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({
    scope: state.scope,
    scopeSettings: state.scopeSettings,
    settings: state.settings,
    updateSetting: state.updateSetting,
    updateSettingWithScope: state.save,
    resetToGlobal: state.reset,
  }),
}));
vi.mock('@/utils/settingsScope', () => ({ useIsOverriddenByProject: () => () => state.overridden }));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
  state.overridden = false;
});

describe('settings of one kind of agent', () => {
  it('leaves the web tools of external agents editable whichever agent is the default', () => {
    state.scopeSettings = { harness: 'native' };
    state.settings = { harness: 'native' };
    state.scope = 'global';
    render(<WebToolsRow />);
    fireEvent.click(screen.getByRole('switch'));
    expect(state.save).toHaveBeenLastCalledWith('webTools', true, 'global', { throwOnError: true });
    cleanup();

    state.scope = 'project';
    render(<WebToolsRow />);
    chooseValue(screen.getByRole('combobox'), 'on');
    expect(state.save).toHaveBeenLastCalledWith('webTools', true, 'project', { throwOnError: true });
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
    expect(state.save).toHaveBeenCalledWith('computerUse', false, 'global', { throwOnError: true });
    expect(screen.getByText(i18n.t('general.computerUse.description', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('leaves them editable for Claude Code', () => {
    state.scope = 'global';
    state.scopeSettings = { harness: 'claude' };
    state.settings = { harness: 'claude' };
    render(<><WebToolsRow /><ComputerUseRow /></>);
    const switches = screen.getAllByRole('switch');
    for (const toggle of switches) expect(toggle).toBeEnabled();
  });

  it('follows the inherited native harness in project scope without a project override', () => {
    state.scope = 'project';
    state.scopeSettings = {};
    state.settings = { harness: 'native' };
    render(<ComputerUseRow />);
    expect(screen.getByRole('combobox')).toBeDisabled();
    expect(screen.getByText(i18n.t('native.computerUseGlobalOnly', { ns: 'settings' }))).toBeInTheDocument();
  });

  it('lets a value the project holds be given back, though its built-in agent does not read it', () => {
    state.scope = 'project';
    state.scopeSettings = { computerUse: false };
    state.settings = { harness: 'native', computerUse: false };
    render(<ComputerUseRow />);
    expect(screen.getByRole('combobox')).toHaveValue('off');
    chooseValue(screen.getByRole('combobox'), 'inherit');
    expect(state.reset).toHaveBeenCalledWith('computerUse', { throwOnError: true });
  });

  it('locks computer use for all projects over the project\'s value only while the project\'s agent reads that', () => {
    const lock = 'The project overrides this. Changing it here has no effect';
    state.scope = 'global';
    state.overridden = true;
    state.scopeSettings = {};
    state.settings = { harness: 'native', computerUse: false };
    const builtIn = render(<ComputerUseRow />);
    expect(screen.queryAllByTitle(lock)).toHaveLength(0);
    builtIn.unmount();
    state.settings = { harness: 'claude', computerUse: false };
    render(<ComputerUseRow />);
    expect(screen.queryAllByTitle(lock)).not.toHaveLength(0);
  });

  it('respects an explicit project override back to Claude Code or an ACP harness', () => {
    for (const harness of ['claude', 'opencode']) {
      state.scope = 'project';
      state.scopeSettings = { harness };
      state.settings = { harness };
      render(<><WebToolsRow /><ComputerUseRow /></>);
      for (const choice of screen.getAllByRole('combobox')) expect(choice).toBeEnabled();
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

  it('hands the computer over only on the global tab, with computer use on, whichever agent is the default', () => {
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
    // Chats on the built-in agent still read it, so it stays open and names whom it is for.
    state.scopeSettings = { harness: 'claude', computerUse: true };
    render(<ComputerUseFullControlRow />);
    expect(screen.getByRole('switch')).toBeEnabled();
    expect(screen.getByText(/^The built-in agent uses the computer/)).toBeInTheDocument();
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
    cleanup();

    state.scope = 'global';
    state.scopeSettings = { harness: 'claude', computerUse: true };
    render(<ComputerUseLowEffortRow />);
    expect(screen.getByRole('switch')).toBeEnabled();
  });

  it('turns the command sandbox on only on the global tab, whichever agent is the default', () => {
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
    expect(screen.getByRole('switch')).toBeEnabled();
    // Said about the built-in agent, and no promise of an approval that Bypass permissions never asks for.
    expect(screen.getByText("Off: the built-in agent's commands run with your own file and network access.")).toBeInTheDocument();
  });
});
