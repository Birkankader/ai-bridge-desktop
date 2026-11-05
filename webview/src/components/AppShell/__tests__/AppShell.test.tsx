import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render, screen, fireEvent, act, within } from '@testing-library/react';
import { MemoryRouter, Route, Routes } from 'react-router-dom';
import { MessageType } from '@/shared';
import { useAppShell, useSessionActivity, usePublishSessionWaiting } from '../AppShellContext';
import { RailToggleButton } from '../RailToggleButton';
import { NARROW_QUERY, TOGGLE_RAIL_EVENT, persistRailCollapsed, readRailCollapsed, isToggleRailShortcut } from '../railState';

// The rail has its own suite; here it is a stub that shows what the shell hands it.
vi.mock('../SessionRail', () => ({
  SessionRail: ({ onWidthChange }: { onWidthChange?: (width: number) => void }) => {
    const shell = useAppShell();
    const { waiting } = useSessionActivity();
    return (
      <nav aria-label="rail" id={shell.railId} hidden={!shell.railVisible}>
        <span data-testid="rail-state">{`visible=${shell.railVisible} narrow=${shell.narrow} waiting=${waiting}`}</span>
        <RailToggleButton />
        <button type="button" onClick={shell.hideRail}>hide</button>
        <button type="button" onClick={() => onWidthChange?.(360)}>widen</button>
      </nav>
    );
  },
}));

type Listener = (message: { payload?: Record<string, unknown> }) => void;
const listeners = new Map<string, Listener>();
const send = vi.fn();
const subscribe = (type: string, cb: Listener) => {
  listeners.set(type, cb);
  return () => listeners.delete(type);
};
vi.mock('@/contexts/BridgeContext', () => ({
  useBridgeContext: () => ({ send, subscribe, isConnected: true }),
}));

import { AppShell } from '../AppShell';

let narrow = false;
let mediaListener: (() => void) | null = null;

function installMatchMedia() {
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: (query: string) => ({
      get matches() { return query === NARROW_QUERY && narrow; },
      media: query,
      addEventListener: (_: string, cb: () => void) => { mediaListener = cb; },
      removeEventListener: () => { mediaListener = null; },
      addListener: () => {}, removeListener: () => {}, dispatchEvent: () => false, onchange: null,
    }),
  });
}

function Waiting({ waiting }: { waiting: boolean }) {
  usePublishSessionWaiting(waiting);
  return <div>chat</div>;
}

function renderShell(path = '/sessions/new', routeElement: JSX.Element = <div>chat</div>) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route element={<AppShell />}>
          <Route path="/" element={<div>selector</div>} />
          <Route path="/sessions/new" element={routeElement} />
        </Route>
      </Routes>
    </MemoryRouter>,
  );
}

const railState = () => screen.getByTestId('rail-state').textContent;

beforeEach(() => {
  localStorage.clear();
  listeners.clear();
  send.mockReset();
  send.mockResolvedValue({});
  narrow = false;
  installMatchMedia();
});
afterEach(() => { mediaListener = null; });

describe('AppShell', () => {
  it('shows the rail beside the routed screen', () => {
    renderShell();
    expect(screen.getByText('chat')).toBeInTheDocument();
    expect(railState()).toContain('visible=true');
    expect(screen.getByRole('navigation', { name: 'rail' })).toBeVisible();
  });

  it('clips its content instead of hiding it, so no script can scroll the whole shell', () => {
    // An `overflow: hidden` shell is still a scroll container: scrollIntoView on the
    // chat's bottom once lifted everything, leaving the composer at the window's top.
    const { container } = renderShell();
    const shell = container.querySelector('[data-app-shell]');
    expect(shell).toHaveClass('overflow-clip');
    expect(shell).not.toHaveClass('overflow-hidden');
  });

  it('is a layout route: the rail keeps its place while the routed screen changes', () => {
    const { rerender } = renderShell('/');
    const rail = screen.getByRole('navigation', { name: 'rail' });
    expect(screen.getByText('selector')).toBeInTheDocument();
    rerender(
      <MemoryRouter initialEntries={['/']}>
        <Routes>
          <Route element={<AppShell />}><Route path="/" element={<div>selector</div>} /></Route>
        </Routes>
      </MemoryRouter>,
    );
    expect(screen.getByRole('navigation', { name: 'rail' })).toBe(rail);
  });

  it('publishes the rail\'s live width as --shell-rail-offset, and none while the rail is away', () => {
    const { container } = renderShell();
    const shell = container.querySelector<HTMLElement>('[data-app-shell]')!;
    expect(shell.style.getPropertyValue('--shell-rail-offset')).toBe('288px');
    fireEvent.click(screen.getByRole('button', { name: 'widen' }));
    expect(shell.style.getPropertyValue('--shell-rail-offset')).toBe('360px');
    fireEvent.click(screen.getByRole('button', { name: 'hide' }));
    expect(shell.style.getPropertyValue('--shell-rail-offset')).toBe('0px');
  });

  it('collapses with the toggle and remembers it', () => {
    const { unmount } = renderShell();
    fireEvent.click(screen.getByRole('button', { name: 'Hide sidebar' }));
    expect(railState()).toContain('visible=false');
    expect(readRailCollapsed()).toBe(true);
    unmount();

    renderShell();
    expect(railState()).toContain('visible=false');
    // The way back is the toggle, which now says "show". (On a chat route the
    // visible one is in the conversation's header; here it is the stub rail's.)
    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    expect(railState()).toContain('visible=true');
    expect(readRailCollapsed()).toBe(false);
  });

  it('opens collapsed when it was left collapsed', () => {
    persistRailCollapsed(true);
    renderShell();
    expect(railState()).toContain('visible=false');
  });

  it('toggles on the palette item and the key binding, which are the same event', () => {
    renderShell();
    act(() => { window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT)); });
    expect(railState()).toContain('visible=false');
    act(() => { window.dispatchEvent(new CustomEvent(TOGGLE_RAIL_EVENT)); });
    expect(railState()).toContain('visible=true');
  });

  it('gives the toggle the rail it controls and the state it is in', () => {
    renderShell();
    const toggle = screen.getByRole('button', { name: 'Hide sidebar' });
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    expect(toggle.getAttribute('aria-controls')).toBe(screen.getByRole('navigation', { name: 'rail' }).id);
    expect(toggle.getAttribute('title')).toMatch(/Ctrl\+B|⌘B/);
  });

  it('gives a screen with no header of its own a thin bar for the toggle while the rail is away', () => {
    persistRailCollapsed(true);
    renderShell('/');
    // The stub rail's toggle and the bar's: two buttons, the rail's out of sight.
    expect(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true }).length).toBe(2);
    expect(screen.getByRole('button', { name: 'Show sidebar' })).toBeVisible();
  });

  it('leaves the toggle to the conversation\'s own header on a chat route', () => {
    persistRailCollapsed(true);
    renderShell('/sessions/new');
    // Only the (hidden) rail's own toggle: the chat header draws the other.
    expect(screen.queryByRole('button', { name: 'Show sidebar' })).not.toBeInTheDocument();
  });

  it('carries what the conversation publishes to the rail', () => {
    const { rerender } = renderShell('/sessions/new', <Waiting waiting={false} />);
    expect(railState()).toContain('waiting=false');
    rerender(
      <MemoryRouter initialEntries={['/sessions/new']}>
        <Routes>
          <Route element={<AppShell />}><Route path="/sessions/new" element={<Waiting waiting />} /></Route>
        </Routes>
      </MemoryRouter>,
    );
    expect(railState()).toContain('waiting=true');
  });

  it('clears the waiting signal when the conversation that raised it goes away', () => {
    const { unmount } = renderShell('/sessions/new', <Waiting waiting />);
    expect(railState()).toContain('waiting=true');
    unmount();

    renderShell('/');
    expect(railState()).toContain('waiting=false');
  });
});

describe('AppShell — the project list', () => {
  it('is requested when the rail is on screen', () => {
    renderShell();
    expect(send).toHaveBeenCalledWith(MessageType.GET_PROJECTS, {});
  });

  it('is not requested by a window that opens with the rail collapsed, until the rail is shown', () => {
    persistRailCollapsed(true);
    renderShell();
    expect(send).not.toHaveBeenCalled();

    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    expect(send).toHaveBeenCalledWith(MessageType.GET_PROJECTS, {});
  });
});

describe('AppShell — a narrow window', () => {
  beforeEach(() => { narrow = true; });

  it('starts with the rail away and does not take the stored preference for it', () => {
    renderShell();
    expect(railState()).toContain('narrow=true');
    expect(railState()).toContain('visible=false');
    expect(screen.queryByTestId('rail-scrim')).not.toBeInTheDocument();
  });

  it('opens the rail as a drawer over a scrim, and closes it with the scrim, Escape or the toggle', () => {
    renderShell();
    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    expect(railState()).toContain('visible=true');
    expect(screen.getByTestId('rail-scrim')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('rail-scrim'));
    expect(railState()).toContain('visible=false');

    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(railState()).toContain('visible=false');

    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    fireEvent.click(screen.getByRole('button', { name: 'Hide sidebar' }));
    expect(railState()).toContain('visible=false');
  });

  it('does not write the drawer into the remembered preference', () => {
    renderShell();
    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    fireEvent.click(screen.getByTestId('rail-scrim'));
    expect(localStorage.getItem('aibridge:shell:rail-collapsed')).toBeNull();
  });

  it('docks the rail again, as remembered, when the window is widened', () => {
    renderShell();
    fireEvent.click(screen.getAllByRole('button', { name: 'Show sidebar', hidden: true })[0]);
    expect(railState()).toContain('visible=true');

    narrow = false;
    act(() => mediaListener?.());
    expect(railState()).toContain('narrow=false');
    // Never collapsed by the user, so docked and visible; and no drawer scrim.
    expect(railState()).toContain('visible=true');
    expect(screen.queryByTestId('rail-scrim')).not.toBeInTheDocument();
  });

  it('does not take Escape away from the page while the drawer is closed', () => {
    renderShell();
    const event = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true });
    window.dispatchEvent(event);
    expect(event.defaultPrevented).toBe(false);
  });
});

describe('the rail shortcut', () => {
  const key = (init: KeyboardEventInit) => new KeyboardEvent('keydown', init);

  it('is Ctrl+B or Cmd+B and nothing wider', () => {
    expect(isToggleRailShortcut(key({ key: 'b', ctrlKey: true }))).toBe(true);
    expect(isToggleRailShortcut(key({ key: 'B', metaKey: true }))).toBe(true);
    expect(isToggleRailShortcut(key({ key: 'b' }))).toBe(false);
    expect(isToggleRailShortcut(key({ key: 'b', ctrlKey: true, shiftKey: true }))).toBe(false);
    expect(isToggleRailShortcut(key({ key: 'b', ctrlKey: true, altKey: true }))).toBe(false);
    expect(isToggleRailShortcut(key({ key: 'n', ctrlKey: true }))).toBe(false);
  });
});

describe('RailToggleButton outside a shell', () => {
  it('draws nothing, so a header rendered without a shell has no dead button', () => {
    const { container } = render(<RailToggleButton />);
    expect(container).toBeEmptyDOMElement();
    expect(within(document.body).queryByRole('button')).toBeNull();
  });
});
