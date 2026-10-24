import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, render, screen } from '@testing-library/react';

// Importing App pulls in the api singleton, which starts the bridge at module level. A socket that
// never opens keeps this file off the network without changing anything the gate looks at.
vi.hoisted(() => {
  class InertSocket {
    static OPEN = 1;
    readyState = 0;
    send() {}
    close() {}
  }
  globalThis.WebSocket = InertSocket as unknown as typeof WebSocket;
});

// The gate under test is the first thing App decides: render the app, or ONLY the 403 block.
// Everything below it is replaced with markers so the assertion is about which side was chosen.
const gate = vi.hoisted(() => ({
  remoteBlocked: false,
  pairing: { state: 'idle', reason: null } as { state: string; reason: string | null },
  listeners: new Set<() => void>(),
}));

vi.mock('../api/bridge/authToken', async importActual => {
  const actual = await importActual<typeof import('../api/bridge/authToken')>();
  return {
    ...actual,
    isRemoteBlocked: () => gate.remoteBlocked,
    getPairingStatus: () => ({ ...gate.pairing }),
    subscribePairingStatus: (callback: () => void) => {
      gate.listeners.add(callback);
      return () => { gate.listeners.delete(callback); };
    },
  };
});
vi.mock('../contexts', () => ({ AppProviders: () => <div data-testid="app-shell" /> }));
vi.mock('../components/ForbiddenNotice', () => ({ ForbiddenNotice: () => <div data-testid="forbidden" /> }));
// Pages are only imported by App's route table, which the mocked AppProviders never renders.
vi.mock('../pages/ChatPage', () => ({ ChatPage: () => null }));
vi.mock('../pages/ProjectSelectorPage', () => ({ ProjectSelectorPage: () => null }));
vi.mock('../pages/SettingsPage/SettingsOverlay', () => ({ SettingsOverlay: () => null }));

import App from '../App';

const realLocation = window.location;

function setHostname(hostname: string) {
  Object.defineProperty(window, 'location', { configurable: true, value: { ...realLocation, hostname } });
}

/** A pairing change as authToken announces it: state first, then every subscriber. */
function setPairing(state: string, reason: string | null = null) {
  act(() => {
    gate.pairing = { state, reason };
    gate.listeners.forEach(listener => listener());
  });
}

function expectBlocked() {
  expect(screen.getByTestId('forbidden')).toBeInTheDocument();
  expect(screen.queryByTestId('app-shell')).not.toBeInTheDocument();
}

function expectShell() {
  expect(screen.getByTestId('app-shell')).toBeInTheDocument();
  expect(screen.queryByTestId('forbidden')).not.toBeInTheDocument();
}

beforeEach(() => {
  gate.remoteBlocked = false;
  gate.pairing = { state: 'idle', reason: null };
  gate.listeners.clear();
  setHostname('localhost');
});

afterEach(() => {
  cleanup();
  Object.defineProperty(window, 'location', { configurable: true, value: realLocation });
});

describe('App access gate', () => {
  it('shows only the 403 block for an unpaired remote device, with no app shell behind it', () => {
    setHostname('abc.trycloudflare.com');
    gate.remoteBlocked = true;

    render(<App />);

    expectBlocked();
  });

  it('blocks a remote device whose pairing failed, whatever the reason', () => {
    setHostname('abc.trycloudflare.com');
    gate.pairing = { state: 'failed', reason: 'expired' };

    render(<App />);

    expectBlocked();
  });

  it.each(['expired', 'locked', 'network'] as const)('blocks a remote device for the failure reason "%s"', reason => {
    setHostname('abc.trycloudflare.com');
    gate.pairing = { state: 'failed', reason };

    render(<App />);

    expectBlocked();
  });

  it('keeps a local panel in the app when its pairing failed (#302: split panes race for one code)', () => {
    setHostname('localhost');
    gate.pairing = { state: 'failed', reason: 'expired' };

    render(<App />);

    expectShell();
  });

  it.each(['127.0.0.1', '::1', '[::1]'])('treats %s as local as well', hostname => {
    setHostname(hostname);
    gate.pairing = { state: 'failed', reason: 'network' };

    render(<App />);

    expectShell();
  });

  it('renders the app when pairing is idle', () => {
    render(<App />);

    expectShell();
  });

  it.each(['pairing', 'paired'] as const)('does not block a remote device while pairing is "%s"', state => {
    setHostname('abc.trycloudflare.com');
    gate.pairing = { state, reason: null };

    render(<App />);

    expectShell();
  });

  it('flips to the 403 block when pairing fails after mount on a remote host', () => {
    setHostname('abc.trycloudflare.com');
    render(<App />);
    expectShell();

    setPairing('failed', 'locked');

    expectBlocked();
  });

  it('stays in the app when pairing fails after mount on a local host', () => {
    render(<App />);
    expectShell();

    setPairing('failed', 'expired');

    expectShell();
  });

  it('unsubscribes from the pairing status when unmounted', () => {
    const { unmount } = render(<App />);
    expect(gate.listeners.size).toBe(1);

    unmount();

    expect(gate.listeners.size).toBe(0);
  });
});
