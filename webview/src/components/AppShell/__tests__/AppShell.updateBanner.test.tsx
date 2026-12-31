import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { MessageType } from '@/shared';

/**
 * A newer AI Bridge is offered on every screen of the shell: by the card in the rail, or by the banner
 * while the rail is away, never by both. The conversation draws the banner in its own
 * BannerArea, under its header, so the shell must not draw a second one there; the project selector
 * gets it from the shell, and Settings draws it under its own header (SettingsLayout).
 */

vi.mock('../SessionRail', () => ({ SessionRail: () => <nav aria-label="rail" /> }));
// The settings page's own content needs its app contexts; the banner's placement
// in its layout is what this suite checks.
vi.mock('@/pages/SettingsPage/CategoryPage', () => ({ CategoryPage: () => <div>settings page</div> }));
vi.mock('@/pages/SettingsPage/ScopeTabs', () => ({ ScopeTabs: () => null }));

type Handler = (message: { payload?: unknown }) => void;
const handlers = new Map<string, Set<Handler>>();
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({
    isConnected: true,
    send: vi.fn().mockResolvedValue({ status: 'ok' }),
    subscribe: (type: string, handler: Handler) => {
      if (!handlers.has(type)) handlers.set(type, new Set());
      handlers.get(type)!.add(handler);
      return () => handlers.get(type)!.delete(handler);
    },
  }),
}));

import { AppUpdateProvider } from '@/contexts/AppUpdateContext';
import { AppShell } from '../AppShell';
import { SettingsLayout } from '@/pages/SettingsPage/SettingsLayout';
import { SettingsSearchProvider } from '@/pages/SettingsPage/SettingsSearch';
import { categoryById } from '@/pages/SettingsPage/catalog';

function renderShell(path: string) {
  return render(
    <AppUpdateProvider>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route element={<AppShell />}>
            <Route path="/" element={<div>selector</div>} />
            <Route path="/sessions/new" element={<div>chat</div>} />
            <Route path="/settings/about" element={
              <SettingsSearchProvider><SettingsLayout category={categoryById('about')} /></SettingsSearchProvider>
            } />
          </Route>
        </Routes>
      </MemoryRouter>
    </AppUpdateProvider>,
  );
}

const announce = () =>
  act(() => {
    handlers.get(MessageType.UPDATE_AVAILABLE)?.forEach((handler) => handler({ payload: { version: '0.14.0', currentVersion: '0.13.0' } }));
  });

beforeEach(() => {
  handlers.clear();
  sessionStorage.clear();
  localStorage.setItem('aibridge:shell:rail-collapsed', '1');
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: () => ({ matches: false, addEventListener: () => {}, removeEventListener: () => {} }),
  });
});
afterEach(cleanup);

describe('the update banner in the shell', () => {
  it('is on the project selector', () => {
    renderShell('/');
    expect(screen.queryByTestId('update-banner')).toBeNull();
    announce();
    expect(screen.getByTestId('update-banner')).toHaveTextContent('AI Bridge 0.14.0 is available');
    expect(screen.getByText('selector')).toBeInTheDocument();
  });

  it('leaves the offer to the card in the rail while the rail is there', () => {
    localStorage.removeItem('aibridge:shell:rail-collapsed');
    for (const path of ['/', '/settings/about']) {
      renderShell(path);
      announce();
      expect(screen.queryByTestId('update-banner'), path).toBeNull();
      cleanup();
    }
  });

  it('is on Settings', () => {
    renderShell('/settings/about');
    announce();
    expect(screen.getAllByTestId('update-banner')).toHaveLength(1);
  });

  it('is left to the conversation on a chat route', () => {
    renderShell('/sessions/new');
    announce();
    expect(screen.queryByTestId('update-banner')).toBeNull();
  });
});
