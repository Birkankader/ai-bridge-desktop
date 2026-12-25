import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes, useNavigate } from 'react-router-dom';
import { resetPanelLayout, setPanelDock, setPanelOpen, setSidePanelWidth } from '@/pages/ChatPage/panels/panelState';
import { useAppShell } from '../AppShellContext';
import { RailToggleButton } from '../RailToggleButton';
import { RAIL_WIDTH_PX, TOGGLE_RAIL_EVENT, persistRailCollapsed, readRailCollapsed } from '../railState';

/**
 * The side dock needs room for its tabs. Where the docked rail would take it, the rail is a drawer
 * for as long as the dock is open, and the user's own choice to have it docked is never written over.
 */

vi.mock('../SessionRail', () => ({
  SessionRail: () => {
    const shell = useAppShell();
    return (
      <nav aria-label="rail" id={shell.railId} tabIndex={-1} hidden={!shell.railVisible} data-drawer={shell.narrow}>
        <RailToggleButton />
        <input type="search" aria-label="search" />
      </nav>
    );
  },
}));
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({}), subscribe: () => () => {}, isConnected: true }),
}));

import { AppShell } from '../AppShell';

/** The narrowest shell with room for the rail at its width, the chat's least width and the dock's tabs. */
const ENOUGH = RAIL_WIDTH_PX + 360 + 480;

let width = 0;
const clientWidth = Object.getOwnPropertyDescriptor(Element.prototype, 'clientWidth')!;

const rail = () => document.querySelector('nav')!;
const isDrawer = () => rail().dataset.drawer === 'true';
const resize = (to: number) => act(() => { width = to; window.dispatchEvent(new Event('resize')); });
const openDock = () => act(() => setPanelOpen('changes', true));
const closeDock = () => act(() => setPanelOpen('changes', false));

function Page({ to }: { to: string }) {
  const navigate = useNavigate();
  return <><RailToggleButton /><button type="button" onClick={() => navigate(to)}>go</button></>;
}

function renderShell(at = ENOUGH - 1) {
  width = at;
  render(
    <MemoryRouter initialEntries={['/sessions/new']}>
      <Routes>
        <Route element={<AppShell />}>
          <Route path="/sessions/new" element={<Page to="/settings/general" />} />
          <Route path="/settings/general" element={<Page to="/sessions/new" />} />
        </Route>
      </Routes>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  localStorage.clear();
  resetPanelLayout();
  vi.stubGlobal('ResizeObserver', undefined);
  Object.defineProperty(Element.prototype, 'clientWidth', {
    configurable: true,
    get(this: Element) { return this.hasAttribute('data-app-shell') ? width : 0; },
  });
});
afterEach(() => {
  Object.defineProperty(Element.prototype, 'clientWidth', clientWidth);
  vi.unstubAllGlobals();
  act(() => resetPanelLayout());
  document.body.innerHTML = '';
});

describe('the rail beside an open side dock', () => {
  it('is a drawer while there is too little room, and docked again when the dock closes', () => {
    renderShell();
    expect(isDrawer()).toBe(false);
    openDock();
    expect(isDrawer()).toBe(true);
    expect(rail()).toHaveAttribute('hidden');

    act(() => { window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT)); });
    expect(rail()).not.toHaveAttribute('hidden');
    act(() => { window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT)); });

    closeDock();
    expect(isDrawer()).toBe(false);
    expect(rail()).not.toHaveAttribute('hidden');
    expect(readRailCollapsed()).toBe(false);
  });

  it('stays docked where the dock has room for its tabs, and follows the window', () => {
    renderShell(ENOUGH);
    openDock();
    expect(isDrawer()).toBe(false);
    resize(ENOUGH - 1);
    expect(isDrawer()).toBe(true);
    resize(ENOUGH);
    expect(isDrawer()).toBe(false);
  });

  it('asks for no more room than a dock the user made smaller has', () => {
    act(() => setSidePanelWidth(360, true));
    renderShell(ENOUGH - 120);
    openDock();
    expect(isDrawer()).toBe(false);
  });

  it('stays docked while the panels are at the foot', () => {
    act(() => setPanelDock('bottom'));
    renderShell();
    openDock();
    expect(isDrawer()).toBe(false);
  });

  it('is docked on every other page, where the panels are out of sight', () => {
    renderShell();
    openDock();
    fireEvent.click(screen.getByRole('button', { name: 'go' }));
    expect(isDrawer()).toBe(false);
    fireEvent.click(screen.getByRole('button', { name: 'go' }));
    expect(isDrawer()).toBe(true);
  });

  it('stays away after the dock closes when the user had it away', () => {
    persistRailCollapsed(true);
    renderShell();
    openDock();
    closeDock();
    expect(rail()).toHaveAttribute('hidden');
  });

  it('does not go away under a user who types in it', () => {
    renderShell();
    const search = screen.getByRole('searchbox', { name: 'search' });
    act(() => search.focus());
    openDock();
    expect(isDrawer()).toBe(true);
    expect(rail()).not.toHaveAttribute('hidden');
    expect(search).toHaveFocus();

    fireEvent.keyDown(search, { key: 'Escape' });
    expect(rail()).toHaveAttribute('hidden');
    expect(rail()).not.toContainElement(document.activeElement as HTMLElement);
    expect(document.activeElement).toHaveAttribute('aria-controls', rail().id);
  });
});
