import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { ApprovalPanel } from '@/pages/ChatPage/ApprovalPanel';
import { useAppShell } from '../AppShellContext';
import { NARROW_QUERY, TOGGLE_RAIL_EVENT } from '../railState';

/**
 * The narrow window's drawer is a modal over the conversation: Escape closes it
 * (and is not also the card's Escape), focus stays inside it and returns to where
 * it was, the conversation behind it is inert, and digit keys do not answer a
 * waiting permission request under it.
 */

// SessionRail has its own suite; here it is a drawer with a few controls to tab between. It is
// not drawn at all while closed (a browser refuses focus inside a hidden element; jsdom does
// not, and would let React hand focus back to the element that just closed).
vi.mock('../SessionRail', () => ({
  SessionRail: () => {
    const shell = useAppShell();
    if (!shell.railVisible) return null;
    return (
      <nav aria-label="rail" id={shell.railId} tabIndex={-1}>
        <button type="button">first</button>
        <input type="search" aria-label="search" />
        <input type="text" aria-label="rename" />
        <button type="button">last</button>
      </nav>
    );
  },
}));

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({}), subscribe: () => () => {}, isConnected: true }),
}));

import { AppShell } from '../AppShell';

const options = [
  { key: '1', label: 'Yes' },
  { key: '2', label: 'Yes, for this session' },
  { key: '3', label: 'No' },
];

let card: { onOptionSelect: ReturnType<typeof vi.fn<(index: number) => void>>; onCancel: ReturnType<typeof vi.fn<() => void>> };

function Conversation() {
  return (
    <div>
      <button type="button">composer</button>
      <ApprovalPanel title="Run this command?" options={options} {...card} />
    </div>
  );
}

function renderNarrowShell() {
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: (query: string) => ({
      matches: query === NARROW_QUERY,
      media: query,
      addEventListener: () => {}, removeEventListener: () => {},
      addListener: () => {}, removeListener: () => {}, dispatchEvent: () => false, onchange: null,
    }),
  });
  return render(
    <MemoryRouter initialEntries={['/sessions/new']}>
      <Routes>
        <Route element={<AppShell />}>
          <Route path="/sessions/new" element={<Conversation />} />
        </Route>
      </Routes>
    </MemoryRouter>,
  );
}

const rail = () => document.querySelector('nav');
const main = () => document.querySelector('[data-app-shell] > div.flex-1') as HTMLElement;
const openDrawer = () => act(() => { window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT)); });

beforeEach(() => {
  localStorage.clear();
  card = { onOptionSelect: vi.fn<(index: number) => void>(), onCancel: vi.fn<() => void>() };
});
afterEach(() => { document.body.innerHTML = ''; });

describe('the narrow drawer as a modal', () => {
  it('makes the conversation inert while it is open, and lifts that on close', () => {
    renderNarrowShell();
    expect(main()).not.toHaveAttribute('inert');

    openDrawer();
    expect(rail()).not.toBeNull();
    expect(main()).toHaveAttribute('inert');

    fireEvent.click(screen.getByTestId('rail-scrim'));
    expect(rail()).toBeNull();
    expect(main()).not.toHaveAttribute('inert');
  });

  it('closes on Escape without that Escape also denying the waiting request', () => {
    renderNarrowShell();
    // The card took focus on mount, as it does.
    expect(screen.getByRole('button', { name: /1\s*Yes$/ })).toHaveFocus();

    openDrawer();
    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

    expect(rail()).toBeNull();
    expect(card.onCancel).not.toHaveBeenCalled();

    // The drawer is gone, so the next Escape is the card's.
    fireEvent.keyDown(screen.getByRole('button', { name: /1\s*Yes$/ }), { key: 'Escape' });
    expect(card.onCancel).toHaveBeenCalledTimes(1);
  });

  it('keeps digit keys and Enter from answering the request under an open drawer', () => {
    renderNarrowShell();
    openDrawer();

    fireEvent.keyDown(document.body, { key: '1' });
    fireEvent.keyDown(document.body, { key: '3' });
    fireEvent.keyDown(document.body, { key: 'Enter' });
    expect(card.onOptionSelect).not.toHaveBeenCalled();
  });

  it('keeps Tab inside the drawer and puts focus back on the opener when it closes', () => {
    renderNarrowShell();
    const composer = screen.getByRole('button', { name: 'composer' });
    act(() => composer.focus());

    openDrawer();
    expect(rail()).toHaveFocus();

    const first = screen.getByRole('button', { name: 'first' });
    const last = screen.getByRole('button', { name: 'last' });
    act(() => last.focus());
    fireEvent.keyDown(last, { key: 'Tab' });
    expect(first).toHaveFocus();
    fireEvent.keyDown(first, { key: 'Tab', shiftKey: true });
    expect(last).toHaveFocus();

    fireEvent.keyDown(last, { key: 'Escape' });
    expect(rail()).toBeNull();
    expect(composer).toHaveFocus();
  });

  it('leaves Escape to a field of the drawer that has a use for it', () => {
    renderNarrowShell();
    openDrawer();
    const rename = screen.getByRole('textbox', { name: 'rename' });
    act(() => rename.focus());
    fireEvent.keyDown(rename, { key: 'Escape' });
    expect(rail()).not.toBeNull();

    const search = screen.getByRole('searchbox', { name: 'search' });
    act(() => search.focus());
    fireEvent.change(search, { target: { value: 'notes' } });
    fireEvent.keyDown(search, { key: 'Escape' });
    expect(rail()).not.toBeNull();

    // An empty search has none.
    fireEvent.change(search, { target: { value: '' } });
    fireEvent.keyDown(search, { key: 'Escape' });
    expect(rail()).toBeNull();
  });
});
