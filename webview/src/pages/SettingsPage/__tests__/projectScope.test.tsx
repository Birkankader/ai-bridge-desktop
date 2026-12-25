import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router-dom';
import { Route } from '@/router';
import { i18n } from '@/i18n';

/**
 * "This project" is a choice made on one page. It holds only while its tabs are on screen, and a
 * setting that has one value for all projects is never changed from it, only led to.
 */
const store = vi.hoisted(() => {
  const listeners = new Set<() => void>();
  return {
    scope: 'global' as 'global' | 'project',
    harness: 'native',
    route: '',
    subscribe: (listener: () => void) => { listeners.add(listener); return () => listeners.delete(listener); },
    setScope: (scope: 'global' | 'project') => { store.scope = scope; listeners.forEach((listener) => listener()); },
    // One function for good, as the providers' own are.
    setClaudeScope: () => {},
  };
});
const navigate = vi.hoisted(() => vi.fn());

vi.mock('@/router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/router')>()),
  useRouter: () => ({ route: store.route, navigate, goBack: vi.fn() }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/project' }),
  useWorkingDirOrNull: () => ({ workingDirectory: '/project' }),
}));
vi.mock('@/contexts/SettingsContext', async () => {
  const { useSyncExternalStore } = await import('react');
  const useStore = () => ({
    scope: useSyncExternalStore(store.subscribe, () => store.scope),
    setScope: store.setScope, settings: { harness: store.harness }, scopeSettings: {}, overrides: [],
    updateSetting: vi.fn(), updateSettingWithScope: vi.fn(), resetToGlobal: vi.fn(), ideAttached: false,
  });
  return { useSettings: useStore, useSettingsOrNull: useStore };
});
vi.mock('@/contexts/ClaudeSettingsContext', () => {
  const claude = () => ({ scope: 'global', setScope: store.setClaudeScope, settings: {}, scopeSettings: {}, overrides: [], updateSetting: vi.fn() });
  return { useClaudeSettings: claude, useClaudeSettingsOrNull: claude };
});
vi.mock('@/contexts/BridgeContext', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@/contexts/BridgeContext')>()),
  useBridgeContext: () => ({ isConnected: false, send: vi.fn(), subscribe: () => () => {} }),
}));
vi.mock('@/hooks/useVersionInfo', () => ({ useVersionInfo: () => ({ pluginVersion: '1.2.3', updatesConfigured: true }) }));
vi.mock('@/contexts/AppUpdateContext', () => ({
  useAppUpdateOrNull: () => null,
  useAppUpdate: () => ({ available: null, install: { phase: 'idle' }, checkNow: vi.fn(), installAndRestart: vi.fn() }),
}));

import { SettingsSearchInput, SettingsSearchProvider } from '../SettingsSearch';
import { SettingsLayout } from '../SettingsLayout';
import { categoryById, type CategoryId } from '../catalog';

const page = (id: CategoryId, state?: object) => {
  store.route = categoryById(id).route;
  return (
    <MemoryRouter initialEntries={[{ pathname: '/settings', state }]}>
      <SettingsSearchProvider>
        <SettingsSearchInput />
        <SettingsLayout category={categoryById(id)} />
      </SettingsSearchProvider>
    </MemoryRouter>
  );
};
const search = (value: string) => {
  fireEvent.change(screen.getByRole('searchbox', { name: 'Find a setting' }), { target: { value } });
  return screen.getByRole('region', { name: 'Matching settings' });
};
const tab = (name: RegExp) => screen.getByRole('tab', { name });

beforeEach(() => {
  navigate.mockReset();
  store.scope = 'global';
  store.harness = 'native';
});

describe('the "This project" tab of the settings', () => {
  it('ends on a page without the tabs and when Settings closes', () => {
    const shown = render(page('appearance'));
    fireEvent.click(tab(/^This project/));
    expect(store.scope).toBe('project');
    shown.rerender(page('shortcuts'));
    expect(screen.queryByRole('tab', { name: 'All projects' })).toBeNull();
    expect(store.scope).toBe('global');

    shown.rerender(page('appearance'));
    fireEvent.click(tab(/^This project/));
    shown.unmount();
    expect(store.scope).toBe('global');
  });

  it('leads to a setting for all projects instead of changing it from here', async () => {
    store.scope = 'project';
    render(page('appearance'));
    const results = search('sound when a turn');
    const found = within(results).getAllByRole('button', { name: 'Go to setting' });
    expect(within(results).queryByRole('switch')).toBeNull();
    // The tabs stay among the results: what the search shows depends on them.
    expect(tab(/^This project/)).toHaveAttribute('aria-selected', 'true');

    await act(async () => fireEvent.click(found[0]));
    expect(store.scope).toBe('global');
    expect(navigate).toHaveBeenCalledWith(Route.SETTINGS_CHAT, { replace: false, settingId: 'notification-sound' });
  });

  it('names the default of a setting it only leads to', () => {
    store.scope = 'project';
    render(page('appearance'));
    const results = search('subagents at once');
    expect(within(results).getByText(/the rest wait\. Default 3\./)).toBeInTheDocument();
    expect(results).not.toHaveTextContent('{{');
  });

  it('keeps the project for a setting it can have a value of its own for', async () => {
    store.scope = 'project';
    render(page('appearance'));
    const label = i18n.t('settings:appearance.softWrap.label');
    const results = search(label);
    const row = within(results).getByRole('combobox', { name: label }).closest<HTMLElement>('[data-setting-id]')!;
    await act(async () => fireEvent.click(within(row).getByRole('button', { name: /^Appearance/ })));
    expect(store.scope).toBe('project');
  });

  it('shows a setting a link names even when it is one for all projects', () => {
    store.scope = 'project';
    render(page('chat', { settingId: 'generate-chat-titles' }));
    expect(store.scope).toBe('global');
    expect(document.querySelector('[data-setting-id="generate-chat-titles"]')).toContainElement(document.activeElement as HTMLElement);
  });
});

describe('where a result lives', () => {
  it('never says the same name twice in a row', () => {
    render(page('appearance'));
    const results = search('response language');
    const crumbs = [...results.querySelectorAll('.workbench-setting-crumb')].map((crumb) => crumb.textContent!);
    expect(crumbs).toContain('Chat & notifications');
    expect(crumbs.filter((crumb) => /(^|› )([^›]+) › \2( ›|$)/.test(crumb))).toEqual([]);
  });
});
