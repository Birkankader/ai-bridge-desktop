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

describe('Files the agent never reads', () => {
  it('reads a comma-separated line as patterns, each once', () => {
    expect(parsePatternList(' .env, *.pem,, secrets/** ,.env ')).toEqual(['.env', '*.pem', 'secrets/**']);
    expect(parsePatternList('   ')).toEqual([]);
  });

  it('saves the patterns when the field loses focus, and only when they changed', () => {
    scopeSettings[SettingKey.NATIVE_READ_DENY] = ['.env'];
    render(<ReadDenyRow />);
    const field = screen.getByLabelText('Files the agent never reads') as HTMLInputElement;
    expect(field.value).toBe('.env');
    fireEvent.blur(field);
    expect(updateSetting).not.toHaveBeenCalled();
    fireEvent.change(field, { target: { value: '.env,  ~/.ssh' } });
    fireEvent.blur(field);
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.NATIVE_READ_DENY, ['.env', '~/.ssh']);
  });

  it('is set on the All projects tab only, and for the built-in agent only', () => {
    scope = 'project';
    const { unmount } = render(<ReadDenyRow />);
    expect(screen.getByLabelText('Files the agent never reads')).toBeDisabled();
    unmount();
    scope = 'global';
    scopeSettings[SettingKey.HARNESS] = 'claude';
    render(<ReadDenyRow />);
    expect(screen.getByLabelText('Files the agent never reads')).toBeDisabled();
  });
});

describe('Network in full access', () => {
  it('is on by default and switches off while the command sandbox is on', () => {
    scopeSettings[SettingKey.COMMAND_SANDBOX] = true;
    render(<FullAccessNetworkRow />);
    const toggle = screen.getByRole('switch', { name: 'Network in full access (Windows)' });
    expect(toggle).toHaveAttribute('aria-checked', 'true');
    expect(toggle).not.toBeDisabled();
    fireEvent.click(toggle);
    expect(updateSetting).toHaveBeenCalledWith(SettingKey.FULL_ACCESS_NETWORK, false);
  });

  it('cannot be changed while the sandbox is off, and says why', () => {
    scopeSettings[SettingKey.COMMAND_SANDBOX] = false;
    render(<FullAccessNetworkRow />);
    expect(screen.getByRole('switch', { name: 'Network in full access (Windows)' })).toBeDisabled();
    expect(screen.getByText('Only matters while the command sandbox is on.')).toBeInTheDocument();
  });
});
