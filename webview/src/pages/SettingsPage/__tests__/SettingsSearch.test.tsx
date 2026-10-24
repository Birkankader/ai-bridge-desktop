import { beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { Route } from '@/router';

const navigate = vi.fn();
vi.mock('@/router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/router')>()),
  useRouter: () => ({ navigate }),
}));
vi.mock('@/contexts/SettingsContext', () => ({ useSettings: () => ({ scope: 'global' }) }));

import { findSettings, SettingsSearchProvider, SettingsTarget } from '../SettingsSearch';
import { SettingsDetails } from '../SettingsDetails';

const identity = (key: string) => key;

beforeEach(() => navigate.mockReset());

describe('findSettings', () => {
  it('matches the user words the report names, in English and Turkish', () => {
    expect(findSettings('RAM', identity).map(item => item.id)).toEqual(['low-resource']);
    expect(findSettings('izin', identity).map(item => item.id)).toEqual(['permissions']);
    expect(findSettings('Enter', identity).map(item => item.id)).toEqual(['send-key']);
    expect(findSettings('diff', identity).map(item => item.id)).toEqual(['diff-view']);
  });

  it('ignores case and Turkish diacritics, and needs every word', () => {
    expect(findSettings('YOĞUNLUK', identity).map(item => item.id)).toEqual(['density']);
    expect(findSettings('yogunluk', identity).map(item => item.id)).toEqual(['density']);
    expect(findSettings('ram izin', identity)).toEqual([]);
    expect(findSettings('   ', identity)).toEqual([]);
  });
});

describe('SettingsSearchProvider', () => {
  function renderSettings() {
    return render(
      <SettingsSearchProvider>
        <SettingsDetails id="chat" title="Chat details">
          <SettingsTarget id="low-resource"><button type="button">Low resource toggle</button></SettingsTarget>
        </SettingsDetails>
      </SettingsSearchProvider>,
    );
  }

  it('opens the closed section, then focuses and marks the setting', () => {
    renderSettings();
    expect(screen.queryByText('Low resource toggle')).toBeNull();

    fireEvent.change(screen.getByRole('searchbox', { name: 'Find a setting' }), { target: { value: 'ram' } });
    fireEvent.click(screen.getByRole('button', { name: /Low Resource Mode/i }));

    const control = screen.getByRole('button', { name: 'Low resource toggle' });
    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_GENERAL);
    expect(document.activeElement).toBe(control);
    expect(control.parentElement?.className).toContain('workbench-setting-match');
    // The query is cleared so the result list does not cover the setting it found.
    expect(screen.getByRole('searchbox', { name: 'Find a setting' })).toHaveValue('');
  });

  it('says so when nothing matches', () => {
    renderSettings();
    fireEvent.change(screen.getByRole('searchbox', { name: 'Find a setting' }), { target: { value: 'zzzz' } });
    expect(screen.getByRole('status').textContent).toBe('No matching settings');
  });
});
