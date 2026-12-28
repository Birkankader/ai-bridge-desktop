import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { useAppShell } from '../AppShellContext';
import { RailToggleButton } from '../RailToggleButton';
import { NARROW_QUERY } from '../railState';

/**
 * The narrow drawer hands focus back to whatever opened it. The toggle that opens
 * it is drawn in the conversation's header only while the rail is away, so it
 * goes while the drawer is open; closing used to leave focus on the page body.
 * These tests open the drawer from that toggle, which AppShell.drawer.test.tsx
 * (its opener is a button that stays) does not.
 */

// A drawer with something to focus, drawn only while open (a browser refuses focus inside a hidden element).
vi.mock('../SessionRail', () => ({
  SessionRail: () => {
    const shell = useAppShell();
    if (!shell.railVisible) return null;
    return (
      <nav aria-label="rail" id={shell.railId} tabIndex={-1}>
        <button type="button">first</button>
      </nav>
    );
  },
}));

vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({}), subscribe: () => () => {}, isConnected: true }),
  useBridgeContextOrNull: () => null,
}));
vi.mock('@/contexts/SessionContext', () => ({
  useSessionContext: () => ({ currentSession: { title: 'A chat' }, currentSessionId: 's1' }),
}));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDirOrNull: () => ({ workingDirectory: '/home/me/proj' }),
  useWorkingDir: () => ({ workingDirectory: '/home/me/proj' }),
}));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => ({ isStreaming: false }) }));
// The controls on the right of the header have their own suites.
vi.mock('@/pages/ChatPage/SessionHeader/CommandsButton', () => ({ CommandsButton: () => null }));
vi.mock('@/pages/ChatPage/SessionHeader/MoreMenu', () => ({ MoreMenu: () => null }));
vi.mock('@/pages/ChatPage/SessionHeader/TaskBoardButton', () => ({ TaskBoardButton: () => null }));

import { AppShell } from '../AppShell';
import { ShellHeader } from '@/pages/ChatPage/SessionHeader/ShellHeader';

/** The toggle as the header drew it before the fix: gone while the rail is on screen. */
function VanishingToggleConversation() {
  const { railVisible } = useAppShell();
  return <div>{!railVisible && <RailToggleButton />}</div>;
}

function renderNarrowShell(conversation: JSX.Element) {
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
          <Route path="/sessions/new" element={conversation} />
        </Route>
      </Routes>
    </MemoryRouter>,
  );
}

const rail = () => document.querySelector('nav');

/** Open the drawer the way a pointer does: the toggle takes focus, then the click. */
function openFromToggle() {
  const toggle = screen.getByRole('button', { name: 'Show sidebar' });
  act(() => toggle.focus());
  fireEvent.click(toggle);
}

beforeEach(() => { localStorage.clear(); });
afterEach(() => { document.body.innerHTML = ''; });

describe('closing the narrow drawer that the header toggle opened', () => {
  it('puts focus on the header toggle, which stays in place under the drawer', () => {
    renderNarrowShell(<ShellHeader />);
    openFromToggle();
    expect(rail()).not.toBeNull();
    // Still drawn (inert beneath the drawer), now offering to hide.
    expect(screen.getByRole('button', { name: 'Hide sidebar' })).toBeInTheDocument();

    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

    expect(rail()).toBeNull();
    expect(screen.getByRole('button', { name: 'Show sidebar' })).toHaveFocus();
  });

  it('gives focus to the toggle that comes back when the opener was gone while the drawer was open', () => {
    renderNarrowShell(<VanishingToggleConversation />);
    openFromToggle();
    expect(rail()).not.toBeNull();
    // The opener is not there any more: that is the situation under test.
    expect(screen.queryByRole('button', { name: 'Show sidebar' })).not.toBeInTheDocument();

    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

    expect(rail()).toBeNull();
    expect(screen.getByRole('button', { name: 'Show sidebar' })).toHaveFocus();
  });

  it('leaves focus on the opener when it is still there, and does not take it for the toggle', () => {
    function Conversation() {
      return (
        <div>
          <RailToggleButton />
          <button type="button">composer</button>
        </div>
      );
    }
    renderNarrowShell(<Conversation />);
    const composer = screen.getByRole('button', { name: 'composer' });
    act(() => composer.focus());
    // The shortcut and the palette item open it without touching the toggle.
    fireEvent.click(screen.getByRole('button', { name: 'Show sidebar' }));
    expect(rail()).not.toBeNull();

    fireEvent.keyDown(document.activeElement ?? document.body, { key: 'Escape' });

    expect(rail()).toBeNull();
    expect(composer).toHaveFocus();
  });
});
