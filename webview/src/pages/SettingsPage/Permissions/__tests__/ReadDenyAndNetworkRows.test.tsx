import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import { SettingKey } from '@/types/settings';

const updateSetting = vi.fn();
let scope: 'global' | 'project' = 'global';
let scopeSettings: Record<string, unknown> = {};
let settings: Record<string, unknown> = {};

vi.mock('@/contexts/SettingsContext', () => ({
  useSettings: () => ({ scope, scopeSettings, settings, updateSetting }),
}));

import { ReadDenyRow, parsePatternList } from '../ReadDenyRow';
import { FullAccessNetworkRow } from '../FullAccessNetworkRow';

beforeEach(() => {
  updateSetting.mockReset();
  scope = 'global';
  scopeSettings = { [SettingKey.HARNESS]: 'native' };
  settings = { ...scopeSettings };
});
afterEach(cleanup);

describe('Files closed to the file tools', () => {
  it('reads a comma-separated line as patterns, each once', () => {
    expect(parsePatternList(' .env, *.pem,, secrets/** ,.env ')).toEqual(['.env', '*.pem', 'secrets/**']);
    expect(parsePatternList('   ')).toEqual([]);
  });

  it('saves the patterns when the field loses focus, and only when they changed', () => {
    scopeSettings[SettingKey.NATIVE_READ_DENY] = ['.env'];
    render(<ReadDenyRow />);
    const field = screen.getByLabelText('Files closed to the file tools') as HTMLInputElement;
    expect(field.value).toBe('.env');
    fireEvent.blur(field);
    expect(updateSetting).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: '.env,  ~/.ssh' } });
    fireEvent.blur(field);
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.NATIVE_READ_DENY, ['.env', '~/.ssh']);
  });

  it('is set on the All projects tab only, whichever agent is the default', () => {
    scope = 'project';
    const { unmount } = render(<ReadDenyRow />);
    expect(screen.getByLabelText('Files closed to the file tools')).toBeDisabled();
    unmount();
    scope = 'global';
    scopeSettings[SettingKey.HARNESS] = 'claude';
    render(<ReadDenyRow />);
    expect(screen.getByLabelText('Files closed to the file tools')).toBeEnabled();
  });

  it('does not let an empty list look like a filled one, and says what it does not close', () => {
    render(<ReadDenyRow />);
    const field = screen.getByLabelText('Files closed to the file tools') as HTMLInputElement;
    expect(field.value).toBe('');
    expect(field.placeholder).toMatch(/^The list is empty/);
    expect(screen.getByText(/built-in agent's file tools.*a command can still read them/)).toBeInTheDocument();
  });
});

describe('Network in Bypass permissions', () => {
  it('is on by default and switches off while the command sandbox is on', () => {
    scopeSettings[SettingKey.COMMAND_SANDBOX] = true;
    render(<FullAccessNetworkRow />);
    const toggle = screen.getByRole('switch', { name: 'Network in Bypass permissions (Windows)' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    expect(toggle).not.toBeDisabled();
    fireEvent.click(toggle);
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.FULL_ACCESS_NETWORK, false);
  });

  it('cannot be changed while the sandbox is off, and says why', () => {
    scopeSettings[SettingKey.COMMAND_SANDBOX] = false;
    render(<FullAccessNetworkRow />);
    expect(screen.getByRole('switch', { name: 'Network in Bypass permissions (Windows)' })).toBeDisabled();
    expect(screen.getByText('Only matters while the command sandbox is on.')).toBeInTheDocument();
  });

  it('stays open under another default agent, as chats on the built-in one still follow it', () => {
    scopeSettings = { [SettingKey.HARNESS]: 'claude', [SettingKey.COMMAND_SANDBOX]: true };
    render(<FullAccessNetworkRow />);
    expect(screen.getByRole('switch', { name: 'Network in Bypass permissions (Windows)' })).toBeEnabled();
  });
});
