import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { MemoryRouter, useNavigate, type NavigateFunction } from 'react-router-dom';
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

let go: NavigateFunction;
/** Moves the window as a link does; the settings' own navigation is the spy above. */
function Mover() {
  go = useNavigate();
  return null;
}

/** The rail is the settings navigation now, so search and results render together. */
function renderSettings(shell: AppShellValue | null = null, settingId?: string) {
  const category = categoryForRoute(mockRoute);
  return render(
    <MemoryRouter initialEntries={[{ pathname: '/settings', state: { settingId } }]}>
      <AppShellContext.Provider value={shell}>
        <Mover />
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
    await waitFor(() => expect(document.getElementById('settings-results')).toHaveFocus());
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

  it('goes on to the page that holds the setting an outside page or an old link names', () => {
    mockRoute = Route.SETTINGS_ABOUT;
    renderSettings(null, 'theme');
    expect(navigate).toHaveBeenCalledTimes(1);
    // Back must not stop on the page that did not have it.
    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_APPEARANCE, { replace: true, settingId: 'theme' });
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
    const sound = within(results).getByRole('combobox', { name: 'Notification sound' }).closest<HTMLElement>('[data-setting-id]')!;
    fireEvent.click(within(sound).getByRole('button', { name: 'Chat & notifications' }));

    // A page of its own in the history: Back returns to where the search began.
    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_CHAT, { replace: false, settingId: 'notification-sound' });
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

  it('keeps the page as it was left behind the results', () => {
    renderSettings();
    const page = document.getElementById('settings-page')!;
    const control = screen.getByRole('switch', { name: 'Low resource mode' });
    fireEvent.change(search(), { target: { value: 'ram' } });
    expect(page).not.toBeVisible();
    // The result is a second one beside the page's own, and the only one to be seen.
    expect(screen.getByRole('switch', { name: 'Low resource mode' })).not.toBe(control);
    fireEvent.change(search(), { target: { value: '' } });
    expect(page).toBeVisible();
    expect(screen.getByRole('switch', { name: 'Low resource mode' })).toBe(control);
  });

  it('puts the keyboard on the results at Enter and on the page once the search is cleared, in a wide window too', async () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });
    fireEvent.keyDown(search(), { key: 'Enter' });
    await waitFor(() => expect(document.getElementById('settings-results')).toHaveFocus());
    fireEvent.click(screen.getByRole('button', { name: 'Clear search' }));
    await waitFor(() => expect(document.getElementById('settings-page')).toHaveFocus());
  });

  it('leaves the setting a result led to once something else is typed', async () => {
    renderSettings();
    fireEvent.change(search(), { target: { value: 'ram' } });
    const results = screen.getByRole('region', { name: 'Matching settings' });
    await act(async () => fireEvent.click(within(results).getByRole('button', { name: /^Appearance/ })));
    const marked = () => document.querySelector('.workbench-setting-match');
    expect(marked()).not.toBeNull();
    fireEvent.change(search(), { target: { value: 'theme' } });
    fireEvent.change(search(), { target: { value: '' } });
    expect(marked()).toBeNull();
  });

  it('shows a page asked for by its own name, whatever was being looked for', async () => {
    renderSettings(null, 'low-resource');
    expect(document.querySelector('.workbench-setting-match')).not.toBeNull();
    fireEvent.change(search(), { target: { value: 'sound' } });
    await act(async () => { await go('/settings'); });
    expect(search()).toHaveValue('');
    expect(document.getElementById('settings-page')).toBeVisible();
    expect(document.querySelector('.workbench-setting-match')).toBeNull();
  });

  it('says how many were found, or that nothing was, in one line that is always there', () => {
    renderSettings();
    const line = screen.getByRole('status');
    expect(line).toBeEmptyDOMElement();
    fireEvent.change(search(), { target: { value: 'ram' } });
    const found = screen.getByRole('region', { name: 'Matching settings' }).querySelectorAll('[data-setting-id]').length;
    expect(line).toHaveTextContent(found === 1 ? '1 setting found' : `${found} settings found`);
    fireEvent.change(search(), { target: { value: 'zzzz' } });
    expect(line).toHaveTextContent('No matching settings');
    expect(screen.getByRole('status')).toBe(line);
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
