/**
 * In the desktop app settings are a page of the shell: the rail stays beside them and they
 * fill the main area. In a browser they remain an overlay over the chat.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { _resetRuntimeCache } from '@/config/environment';
import { persistRailCollapsed } from '../railState';
import { SettingsHeader } from '@/pages/SettingsPage/SettingsHeader';
import { categoryById } from '@/pages/SettingsPage/catalog';

vi.mock('../SessionRail', () => ({ SessionRail: () => <nav aria-label="rail" /> }));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({}), subscribe: () => () => {}, isConnected: true }),
}));

import { AppShell } from '../AppShell';

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };

function renderAt(path: string, state?: unknown) {
  return render(
    <MemoryRouter initialEntries={[{ pathname: path, state }]}>
      <Routes>
        <Route element={<AppShell />}>
          <Route path="/sessions/new" element={<div>chat</div>} />
          <Route path="/settings/*" element={<><SettingsHeader category={categoryById('model')} /><div>settings page</div></>} />
        </Route>
      </Routes>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  localStorage.clear();
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {} }),
  });
});

afterEach(() => {
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
});

describe('AppShell and settings in the desktop app', () => {
  beforeEach(() => {
    markers().__TAURI_INTERNALS__ = {};
    _resetRuntimeCache();
  });

  it('shows the settings page in the main area with the rail beside it', () => {
    renderAt('/settings/general', { backgroundLocation: { pathname: '/sessions/new', search: '' } });
    expect(screen.getByText('settings page')).toBeInTheDocument();
    expect(screen.queryByText('chat')).not.toBeInTheDocument();
    expect(screen.getByRole('navigation', { name: 'rail' })).toBeVisible();
  });

  it('leads to the list of settings from the header while the rail is away', () => {
    persistRailCollapsed(true);
    renderAt('/settings/model');
    // The rail is the list of settings pages here, so its toggle says that in words.
    fireEvent.click(screen.getByRole('button', { name: 'All settings' }));
    expect(screen.getByRole('navigation', { name: 'rail' })).toBeVisible();
    expect(screen.queryByRole('button', { name: 'All settings' })).toBeNull();
  });
});
