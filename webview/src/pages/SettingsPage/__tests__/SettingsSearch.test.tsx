import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { Route } from '@/router';

let mockRoute = Route.SETTINGS_MODEL;
const navigate = vi.fn();
vi.mock('@/router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/router')>()),
  useRouter: () => ({ route: mockRoute, navigate, goBack: vi.fn() }),
}));
vi.mock('../useCloseSettings', () => ({ useCloseSettings: () => vi.fn() }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/project' }),
  useWorkingDirOrNull: () => ({ workingDirectory: '/project' }),
}));
vi.mock('@/contexts/SettingsContext', () => ({
  useSettingsOrNull: () => null,
  useSettings: () => ({
    scope: 'global', setScope: vi.fn(), settings: {}, scopeSettings: {},
    updateSetting: vi.fn(), updateSettingWithScope: vi.fn(), resetToGlobal: vi.fn(), ideAttached: false,
  }),
}));
vi.mock('@/contexts/ClaudeSettingsContext', () => ({
  useClaudeSettingsOrNull: () => null,
  useClaudeSettings: () => ({ scope: 'global', setScope: vi.fn(), settings: {}, scopeSettings: {}, updateSetting: vi.fn() }),
}));

import { SettingsSearchProvider } from '../SettingsSearch';
import { SettingsLayout } from '../SettingsLayout';
import { categoryForRoute } from '../catalog';

function renderSettings() {
  return render(
    <SettingsSearchProvider>
      <SettingsLayout category={categoryForRoute(mockRoute)} />
    </SettingsSearchProvider>,
  );
}

const search = () => screen.getByRole('searchbox', { name: 'Find a setting' });

beforeEach(() => {
  navigate.mockReset();
  mockRoute = Route.SETTINGS_ADVANCED;
});

describe('settings search', () => {
  it('shows a matching row in place, ready to change, under where it lives', () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });

    const results = screen.getByRole('region', { name: 'Matching settings' });
    expect(results.textContent).toContain('Advanced');
    expect(screen.getByRole('switch', { name: 'Low resource mode' })).toBeInTheDocument();
    // No category is current while results stand in for the page.
    expect(screen.getByRole('navigation').querySelector('[aria-current="page"]')).toBeNull();
  });

  it('goes to the page of a result that lives on another page', () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'sound' } });
    const results = screen.getByRole('region', { name: 'Matching settings' });
    fireEvent.click(within(results).getByRole('button', { name: 'Notifications' }));

    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_NOTIFICATIONS);
    // The query is cleared so the result list does not cover the setting it found.
    expect(search()).toHaveValue('');
  });

  it('stays put for a result on the page already open, and focuses its control', async () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });
    const results = screen.getByRole('region', { name: 'Matching settings' });
    await act(async () => fireEvent.click(within(results).getByRole('button', { name: 'Advanced' })));

    expect(navigate).not.toHaveBeenCalled();
    const control = screen.getByRole('switch', { name: 'Low resource mode' });
    expect(document.activeElement).toBe(control);
    expect(control.closest('[data-setting-id]')?.className).toContain('workbench-setting-match');
  });

  it('says so when nothing matches', () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'zzzz' } });
    expect(screen.getByRole('status').textContent).toBe('No matching settings');
  });

  it('clears the search on the first Escape', () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });
    fireEvent.keyDown(search(), { key: 'Escape' });
    expect(search()).toHaveValue('');
  });
});
