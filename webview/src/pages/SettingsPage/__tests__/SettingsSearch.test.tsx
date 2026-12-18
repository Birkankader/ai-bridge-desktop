import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { AppShellContext, type AppShellValue } from '@/components/AppShell/AppShellContext';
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
// The About page's version and update rows read providers this suite does not
// need; search is what is under test.
vi.mock('@/hooks/useVersionInfo', () => ({
  useVersionInfo: () => ({ pluginVersion: '1.2.3', updatesConfigured: true }),
}));
vi.mock('@/contexts/AppUpdateContext', () => ({
  useAppUpdateOrNull: () => null,
  useAppUpdate: () => ({ available: null, install: { phase: 'idle' }, checkNow: vi.fn(), installAndRestart: vi.fn() }),
}));

import { SettingsSearchProvider } from '../SettingsSearch';
import { SettingsNavigation } from '../SettingsNavigation';
import { SettingsLayout } from '../SettingsLayout';
import { categoryForRoute } from '../catalog';

/** The rail is the settings navigation now, so search and results render together. */
function renderSettings(shell: AppShellValue | null = null, settingId?: string) {
  const category = categoryForRoute(mockRoute);
  return render(
    <MemoryRouter initialEntries={[{ pathname: '/settings', state: { settingId } }]}>
      <AppShellContext.Provider value={shell}>
        <SettingsSearchProvider>
          <SettingsNavigation current={category} />
          <SettingsLayout category={category} />
        </SettingsSearchProvider>
      </AppShellContext.Provider>
    </MemoryRouter>,
  );
}

const search = () => screen.getByRole('searchbox', { name: 'Find a setting' });

beforeEach(() => {
  navigate.mockReset();
  mockRoute = Route.SETTINGS_APPEARANCE;
});

describe('settings search', () => {
  it('closes the narrow drawer on selection or Enter and keeps the query visible until cleared', async () => {
    const hideRail = vi.fn();
    renderSettings({
      narrow: true, railVisible: true, hideRail, railId: 'rail', toggleRail: vi.fn(), showRail: vi.fn(),
      projects: {
        projects: [], setProjects: vi.fn(), homeDir: null, userName: null,
        favoritePaths: [], setFavoritePaths: vi.fn(), projectMeta: [], setProjectMeta: vi.fn(),
        isLoading: false, loadFailed: false,
      },
    });
    fireEvent.change(search(), { target: { value: 'ram' } });
    fireEvent.keyDown(search(), { key: 'Enter' });
    expect(hideRail).toHaveBeenCalledOnce();
    await waitFor(() => expect(document.getElementById('settings-page')).toHaveFocus());
    expect(screen.getByRole('heading', { name: 'Matching settings · ram' })).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    expect(search()).toHaveValue('');
    fireEvent.click(screen.getByRole('button', { name: 'Permissions' }));
    expect(hideRail).toHaveBeenCalledTimes(2);
    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_PERMISSIONS);
    await waitFor(() => expect(document.getElementById('settings-page')).toHaveFocus());
  });

  it('focuses a setting passed by an outside page', () => {
    renderSettings(null, 'low-resource');
    expect(screen.getByRole('switch', { name: 'Low resource mode' })).toHaveFocus();
  });

  it('shows a matching row in place, ready to change, under where it lives', () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });

    const results = screen.getByRole('region', { name: 'Matching settings' });
    expect(results.textContent).toContain('Appearance');
    expect(screen.getByRole('switch', { name: 'Low resource mode' })).toBeInTheDocument();
    // No page is current while results stand in for the page.
    expect(document.querySelector('[aria-current="page"]')).toBeNull();
  });

  it('goes to the page of a result that lives on another page', () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'sound' } });
    const results = screen.getByRole('region', { name: 'Matching settings' });
    fireEvent.click(within(results).getByRole('button', { name: /Notifications/ }));

    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_CHAT);
    // The query is cleared so the result list does not cover the setting it found.
    expect(search()).toHaveValue('');
  });

  it('stays put for a result on the page already open, and focuses its control', async () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });
    const results = screen.getByRole('region', { name: 'Matching settings' });
    await act(async () => fireEvent.click(within(results).getByRole('button', { name: /Appearance/ })));

    expect(navigate).not.toHaveBeenCalled();
    const control = screen.getByRole('switch', { name: 'Low resource mode' });
    expect(document.activeElement).toBe(control);
    expect(control.closest('[data-setting-id]')?.className).toContain('workbench-setting-match');
  });

  it('opens the Advanced box for a result folded in it, and lands on its control', async () => {
    renderSettings();
    expect(screen.queryByRole('spinbutton', { name: 'Line spacing' })).toBeNull();
    fireEvent.change(search(), { target: { value: 'line spacing' } });
    const results = screen.getByRole('region', { name: 'Matching settings' });
    await act(async () => fireEvent.click(within(results).getByRole('button', { name: 'Appearance › Advanced' })));

    expect(screen.getByRole('button', { name: /^Advanced/ })).toHaveAttribute('aria-expanded', 'true');
    const control = screen.getByRole('spinbutton', { name: 'Line spacing' });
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

  it('does not leave settings on Escape', () => {
    renderSettings();
    fireEvent.keyDown(document.body, { key: 'Escape' });
    expect(navigate).not.toHaveBeenCalled();
  });
});
