/**
 * A page that Tauri does not host (a plain browser tab) has no host to talk to. It shows one static
 * message and starts nothing: no connection, no log forwarder, no app.
 *
 * The tests that run main.tsx import it fresh (`vi.resetModules()`). Its four style sheets are the heavy
 * part of that (index.css and fonts.css go through Tailwind and PostCSS; this file is about which side of
 * the gate main.tsx takes, not about its styling), so they are replaced by empty modules: the first test
 * went from 1.6 s to 70 ms. On a busy machine the rest of the import can still take longer than the default
 * 5 s, so those tests are also given 20 s.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import { _resetRuntimeCache } from '@/config/environment';
import { NotInTauriNotice, NOT_IN_TAURI_TITLE } from '../NotInTauriNotice';

// @tauri-apps/api is mocked at the module the connector uses: a page that reaches it outside Tauri
// would be trying to connect.
const tauri = vi.hoisted(() => ({ listen: vi.fn(), invoke: vi.fn() }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({ label: 'main', listen: tauri.listen }),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: tauri.invoke }));

// The app itself is replaced by a marker: this file is about which side of the gate main.tsx takes.
vi.mock('../App', () => ({ default: () => <div data-testid="app" /> }));
vi.mock('../index.css', () => ({}));
vi.mock('../theme/fonts.css', () => ({}));
vi.mock('../theme/modern-technical.css', () => ({}));
vi.mock('../styles/workbench.css', () => ({}));
vi.mock('../styles/atmosphere.css', () => ({}));

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };

/** For a test that imports main.tsx afresh. */
const LOAD_MAIN_TIMEOUT = 20_000;

/** Run main.tsx fresh, the way the browser does when it loads the page. */
async function loadMain(): Promise<void> {
  // main.tsx renders with the React it imports fresh, outside this file's act() scope.
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = false;
  vi.resetModules();
  await import('../main');
}

beforeEach(() => {
  tauri.listen.mockReset().mockResolvedValue(() => {});
  tauri.invoke.mockReset().mockResolvedValue(undefined);
  document.body.innerHTML = '<div id="root"><div id="boot-loading" role="status">Loading chat...</div></div>';
  vi.spyOn(console, 'log').mockImplementation(() => {});
  vi.spyOn(console, 'debug').mockImplementation(() => {});
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
});

afterEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  cleanup();
  document.body.innerHTML = '';
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
  vi.restoreAllMocks();
});

describe('NotInTauriNotice', () => {
  it('says that AI Bridge runs as a desktop app', () => {
    render(<NotInTauriNotice />);

    expect(screen.getByRole('alert')).toHaveTextContent('AI Bridge runs as a desktop app');
    expect(NOT_IN_TAURI_TITLE).toBe('AI Bridge runs as a desktop app');
  });
});

describe('main.tsx outside Tauri', () => {
  it('replaces the boot placeholder with the notice, and mounts no app', async () => {
    await loadMain();

    await waitFor(() => expect(screen.getByRole('alert')).toHaveTextContent('AI Bridge runs as a desktop app'));
    expect(document.getElementById('boot-loading')).toBeNull();
    expect(screen.queryByTestId('app')).toBeNull();
  }, LOAD_MAIN_TIMEOUT);

  it('does not try to connect to a host', async () => {
    await loadMain();
    await waitFor(() => expect(screen.getByRole('alert')).toBeInTheDocument());
    // Let anything that would start a connection get on with it.
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(tauri.listen).not.toHaveBeenCalled();
    expect(tauri.invoke).not.toHaveBeenCalled();
  }, LOAD_MAIN_TIMEOUT);
});

describe('main.tsx inside Tauri', () => {
  it('mounts the app and shows no notice', async () => {
    markers().__TAURI_INTERNALS__ = {};
    _resetRuntimeCache();

    await loadMain();

    await waitFor(() => expect(screen.getByTestId('app')).toBeInTheDocument());
    expect(screen.queryByRole('alert')).toBeNull();
  }, LOAD_MAIN_TIMEOUT);
});
