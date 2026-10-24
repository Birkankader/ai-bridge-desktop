import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { MessageType } from '@/shared';
import { OPEN_TUNNEL_EVENT } from '../dock/actions';

const mocks = vi.hoisted(() => ({
  send: vi.fn(),
  openUrl: vi.fn(),
}));
vi.mock('@/hooks', () => ({ useBridge: () => ({ send: mocks.send }) }));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openUrl: mocks.openUrl }) }));

import { useTunnelAction } from '../useTunnelAction';

const AUTH_TOKEN_KEY = 'ai-bridge-auth-token';
const SECRET = 'secret-token';
const PAGE = '/sessions/abc?workingDir=%2Fa%2Fb';

/** The URL handed to the system browser. */
function openedUrl(): URL {
  expect(mocks.openUrl).toHaveBeenCalledOnce();
  return new URL(mocks.openUrl.mock.calls[0]![0] as string);
}

beforeEach(() => {
  mocks.send.mockReset().mockResolvedValue({ status: 'ok', code: 'C0DE' });
  mocks.openUrl.mockReset().mockResolvedValue(undefined);
  window.history.pushState({}, '', PAGE);
  // The tab's own token lives in storage; a browser opened for the user must never be given it.
  window.localStorage.setItem(AUTH_TOKEN_KEY, SECRET);
  window.sessionStorage.setItem(AUTH_TOKEN_KEY, SECRET);
  vi.spyOn(console, 'error').mockImplementation(() => {});
});

afterEach(() => {
  window.localStorage.removeItem(AUTH_TOKEN_KEY);
  window.sessionStorage.removeItem(AUTH_TOKEN_KEY);
  window.history.pushState({}, '', '/');
  vi.restoreAllMocks();
});

describe('useTunnelAction.openInBrowser', () => {
  it('asks for a pairing code and opens the current page with it as ?pair=', async () => {
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await result.current.openInBrowser(); });

    expect(mocks.send).toHaveBeenCalledExactlyOnceWith(MessageType.ISSUE_LOCAL_PAIRING, {});
    const url = openedUrl();
    expect(url.searchParams.get('pair')).toBe('C0DE');
    // The session the user is looking at is what opens, not the start page.
    expect(url.pathname).toBe('/sessions/abc');
    expect(url.searchParams.get('workingDir')).toBe('/a/b');
  });

  it('also accepts the reply wrapped in a payload', async () => {
    mocks.send.mockResolvedValue({ payload: { status: 'ok', code: 'WRAPPED' } });
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await result.current.openInBrowser(); });

    expect(openedUrl().searchParams.get('pair')).toBe('WRAPPED');
  });

  it('never puts the auth token in the URL', async () => {
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await result.current.openInBrowser(); });

    const opened = mocks.openUrl.mock.calls[0]![0] as string;
    expect(opened).not.toContain(SECRET);
    expect(openedUrl().searchParams.has('token')).toBe(false);
    expect(JSON.stringify(mocks.send.mock.calls)).not.toContain(SECRET);
  });

  it('opens without a code when the pairing request fails', async () => {
    mocks.send.mockRejectedValue(new Error('Bridge disconnected'));
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await result.current.openInBrowser(); });

    const url = openedUrl();
    expect(url.searchParams.has('pair')).toBe(false);
    expect(url.pathname).toBe('/sessions/abc');
  });

  it('opens without a code when the backend answers with an error status', async () => {
    mocks.send.mockResolvedValue({ status: 'error', code: 'SHOULD-NOT-BE-USED', error: 'denied' });
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await result.current.openInBrowser(); });

    expect(openedUrl().searchParams.has('pair')).toBe(false);
  });

  it.each([
    ['no code at all', { status: 'ok' }],
    ['a numeric code', { status: 'ok', code: 1234 }],
  ])('opens without a code when the reply carries %s', async (_label, reply) => {
    mocks.send.mockResolvedValue(reply);
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await result.current.openInBrowser(); });

    expect(openedUrl().searchParams.has('pair')).toBe(false);
  });

  it('does not reject when the system browser cannot be opened', async () => {
    mocks.openUrl.mockRejectedValue(new Error('no default browser'));
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { await expect(result.current.openInBrowser()).resolves.toBeUndefined(); });

    expect(console.error).toHaveBeenCalledWith('[useTunnelAction] openUrl failed', expect.any(Error));
  });
});

describe('useTunnelAction.handleClick', () => {
  const tunnelOpened = vi.fn();

  beforeEach(() => {
    tunnelOpened.mockReset();
    window.addEventListener(OPEN_TUNNEL_EVENT, tunnelOpened);
  });

  afterEach(() => {
    window.removeEventListener(OPEN_TUNNEL_EVENT, tunnelOpened);
  });

  it('Ctrl-click opens the session in the browser instead of the modal', async () => {
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { result.current.handleClick({ ctrlKey: true, metaKey: false }); });

    await vi.waitFor(() => expect(mocks.openUrl).toHaveBeenCalledOnce());
    expect(mocks.send).toHaveBeenCalledWith(MessageType.ISSUE_LOCAL_PAIRING, {});
    expect(tunnelOpened).not.toHaveBeenCalled();
  });

  it('Cmd-click opens the session in the browser instead of the modal', async () => {
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { result.current.handleClick({ ctrlKey: false, metaKey: true }); });

    await vi.waitFor(() => expect(mocks.openUrl).toHaveBeenCalledOnce());
    expect(tunnelOpened).not.toHaveBeenCalled();
  });

  it('a plain click asks the app shell to open the tunnel modal and talks to nobody else', async () => {
    const { result } = renderHook(() => useTunnelAction());

    act(() => { result.current.handleClick({ ctrlKey: false, metaKey: false }); });

    expect(tunnelOpened).toHaveBeenCalledOnce();
    expect(tunnelOpened.mock.calls[0]![0]).toBeInstanceOf(CustomEvent);
    expect(mocks.send).not.toHaveBeenCalled();
    expect(mocks.openUrl).not.toHaveBeenCalled();
  });

  it('a rejected openUrl behind a Ctrl-click is handled (vitest fails the run on an unhandled rejection)', async () => {
    mocks.openUrl.mockRejectedValue(new Error('no default browser'));
    const { result } = renderHook(() => useTunnelAction());

    await act(async () => { result.current.handleClick({ ctrlKey: true, metaKey: false }); });
    await vi.waitFor(() => expect(console.error).toHaveBeenCalledWith('[useTunnelAction] openUrl failed', expect.any(Error)));
    // An unhandled rejection surfaces on a later turn of the event loop.
    await new Promise(resolve => setTimeout(resolve, 0));
  });

  it('activate is the plain-click path on its own', () => {
    const { result } = renderHook(() => useTunnelAction());

    act(() => { result.current.activate(); });

    expect(tunnelOpened).toHaveBeenCalledOnce();
  });
});
