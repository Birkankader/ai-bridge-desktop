import { StrictMode } from 'react';
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { act, fireEvent, render, renderHook, screen, waitFor } from '@testing-library/react';
import { QueryClientProvider } from '@tanstack/react-query';
import { createTestQueryClient, makeQueryWrapper } from '@/hooks/queries/__tests__/testQueryClient';
import {
  MessageType,
  McpAuthenticationState,
  McpServerStatus,
  McpTransportType,
  type McpServer,
  type McpServerAuthenticationStatus,
} from '@/shared';

const { bridge, sendMock, subscribeMock, openUrlMock, pushHandlers } = vi.hoisted(() => {
  const pushHandlers = new Set<(message: { type: string; payload: unknown }) => void>();
  const sendMock = vi.fn();
  const subscribeMock = vi.fn((type: string, handler: (message: { type: string; payload: unknown }) => void) => {
    if (type !== 'MCP_SERVER_AUTHENTICATION_STATUS') return () => {};
    pushHandlers.add(handler);
    return () => { pushHandlers.delete(handler); };
  });
  // One object with a stable identity, like the real hook's memoized return.
  // `isConnected` is mutable: a test flips it and re-renders, as the real hook does through React state.
  return { bridge: { isConnected: true, send: sendMock, subscribe: subscribeMock }, sendMock, subscribeMock, openUrlMock: vi.fn(), pushHandlers };
});

vi.mock('@/hooks/useBridge', () => ({ useBridge: () => bridge }));
vi.mock('@/contexts/WorkingDirContext', () => ({
  useWorkingDir: () => ({ workingDirectory: '/work/proj' }),
}));
vi.mock('@/adapters', () => ({ getAdapter: () => ({ openUrl: openUrlMock }) }));
vi.mock('@/hooks/useMcpServerTools', () => ({
  useMcpServerTools: () => ({ data: [], isFetching: false, error: null }),
  // The detail view uses `instanceof` to tell an auth wall apart from a failure;
  // with the hook mocked, the error is always null, so the class only has to exist.
  McpToolsNeedCliSessionError: class McpToolsNeedCliSessionError extends Error {},
}));

import { McpServerDetail } from '../McpServerDetail';
import { useMcpServers } from '@/hooks/useMcpServers';

const NAME = 'aib spaced';
const AUTH_URL = 'https://auth.example.test/authorize?client_id=abc&state=s3cr3t';

function makeServer(overrides: Partial<McpServer> = {}): McpServer {
  return {
    name: NAME,
    status: McpServerStatus.NEEDS_AUTH,
    scope: 'user',
    config: { type: McpTransportType.HTTP, url: 'http://127.0.0.1:19900/mcp' },
    error: null,
    ...overrides,
  };
}

function ackFor(type: string): unknown {
  switch (type) {
    case MessageType.AUTHENTICATE_MCP_SERVER: return { status: 'started' };
    case MessageType.SUBMIT_MCP_OAUTH_CALLBACK_URL: return { status: 'ok' };
    case MessageType.CANCEL_MCP_SERVER_AUTHENTICATION: return { status: 'ok', cancelled: true };
    default: return { status: 'ok' };
  }
}

function setup(server: McpServer = makeServer(), handlers: Partial<Record<string, ReturnType<typeof vi.fn>>> = {}) {
  const client = createTestQueryClient();
  const invalidateQueries = vi.spyOn(client, 'invalidateQueries');
  const props = {
    onBack: vi.fn(),
    onEdit: vi.fn(),
    onReconnect: vi.fn().mockResolvedValue(undefined),
    onClearAuth: vi.fn().mockResolvedValue(undefined),
    onToggleEnabled: vi.fn().mockResolvedValue(undefined),
    onRemove: vi.fn().mockResolvedValue(undefined),
    ...handlers,
  };
  const tree = (s: McpServer) => (
    <StrictMode>
      <QueryClientProvider client={client}>
        <McpServerDetail server={s} {...props} />
      </QueryClientProvider>
    </StrictMode>
  );
  const utils = render(tree(server));
  return { ...utils, props, invalidateQueries, rerenderServer: (s: McpServer) => utils.rerender(tree(s)) };
}

/** Deliver a MCP_SERVER_AUTHENTICATION_STATUS push to whoever is subscribed. */
async function push(status: Partial<McpServerAuthenticationStatus> & { state: McpAuthenticationState }) {
  await act(async () => {
    for (const handler of Array.from(pushHandlers)) {
      handler({ type: MessageType.MCP_SERVER_AUTHENTICATION_STATUS, payload: { name: NAME, ...status } });
    }
  });
}

function sentOfType(type: string) {
  return sendMock.mock.calls.filter(([sent]) => sent === type);
}

async function clickAuthenticate() {
  fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));
  await screen.findByText('Starting sign-in…');
}

async function reachAwaitingCallback(extra: Partial<McpServerAuthenticationStatus> = {}) {
  await clickAuthenticate();
  await push({ state: McpAuthenticationState.AWAITING_CALLBACK, url: AUTH_URL, ...extra });
}

function stubClipboard() {
  const writeText = vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText } });
  return writeText;
}

describe('McpServerDetail sign-in panel', () => {
  beforeEach(() => {
    bridge.isConnected = true;
    pushHandlers.clear();
    sendMock.mockReset();
    sendMock.mockImplementation(async (type: string) => ackFor(type));
    subscribeMock.mockClear();
    openUrlMock.mockReset();
  });

  afterEach(() => {
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: undefined });
  });

  describe('starting a sign-in', () => {
    it('sends AUTHENTICATE_MCP_SERVER with the name and the working directory', async () => {
      setup();
      await clickAuthenticate();

      expect(sendMock).toHaveBeenCalledWith(MessageType.AUTHENTICATE_MCP_SERVER, {
        name: NAME,
        workingDir: '/work/proj',
      });
    });

    it('hides the Authenticate button while the run is going', async () => {
      setup();
      await clickAuthenticate();
      expect(screen.queryByRole('button', { name: 'Authenticate' })).not.toBeInTheDocument();
    });

    it('keeps the status from a push that beats the started ACK', async () => {
      let release!: (value: unknown) => void;
      sendMock.mockImplementation((type: string) =>
        type === MessageType.AUTHENTICATE_MCP_SERVER
          ? new Promise((resolve) => { release = resolve; })
          : Promise.resolve(ackFor(type)),
      );
      setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));
      await push({ state: McpAuthenticationState.AWAITING_CALLBACK, url: AUTH_URL });
      await act(async () => { release({ status: 'started' }); });

      expect(screen.getByText(AUTH_URL)).toBeInTheDocument();
      expect(screen.queryByText('Starting sign-in…')).not.toBeInTheDocument();
    });

    it('is not offered for a connected server', () => {
      setup(makeServer({ status: McpServerStatus.CONNECTED }));
      expect(screen.queryByRole('button', { name: 'Authenticate' })).not.toBeInTheDocument();
    });
  });

  describe('awaiting the redirect', () => {
    it('shows the authorization URL and opens it through the adapter', async () => {
      setup();
      await reachAwaitingCallback();

      expect(screen.getByText(AUTH_URL)).toBeInTheDocument();
      fireEvent.click(screen.getByRole('button', { name: 'Open in browser' }));
      await waitFor(() => expect(openUrlMock).toHaveBeenCalledWith(AUTH_URL));
    });

    it('does not offer to open an address that is not http(s)', async () => {
      setup();
      await reachAwaitingCallback({ url: 'javascript:alert(1)' });

      expect(screen.queryByRole('button', { name: 'Open in browser' })).not.toBeInTheDocument();
    });

    it('copies the link and shows Copied', async () => {
      const writeText = stubClipboard();
      setup();
      await reachAwaitingCallback();

      fireEvent.click(screen.getByRole('button', { name: 'Copy link' }));
      await screen.findByRole('button', { name: 'Copied' });
      expect(writeText).toHaveBeenCalledWith(AUTH_URL);
    });

    it('survives a missing clipboard API', async () => {
      setup();
      await reachAwaitingCallback();

      fireEvent.click(screen.getByRole('button', { name: 'Copy link' }));
      expect(screen.getByRole('button', { name: 'Copy link' })).toBeInTheDocument();
    });

    it('keeps Submit disabled until something is typed', async () => {
      setup();
      await reachAwaitingCallback();

      expect(screen.getByRole('button', { name: 'Submit' })).toBeDisabled();
      fireEvent.change(screen.getByLabelText('Redirect URL'), { target: { value: '   ' } });
      expect(screen.getByRole('button', { name: 'Submit' })).toBeDisabled();
    });

    it('submits the pasted address as SUBMIT_MCP_OAUTH_CALLBACK_URL', async () => {
      setup();
      await reachAwaitingCallback();

      const pasted = 'http://localhost:43125/callback?code=abc&state=xyz';
      fireEvent.change(screen.getByLabelText('Redirect URL'), { target: { value: pasted } });
      fireEvent.click(screen.getByRole('button', { name: 'Submit' }));

      await waitFor(() =>
        expect(sendMock).toHaveBeenCalledWith(MessageType.SUBMIT_MCP_OAUTH_CALLBACK_URL, {
          name: NAME,
          callbackUrl: pasted,
          workingDir: '/work/proj',
        }),
      );
    });

    it('moves to verifying when the backend reports it', async () => {
      setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.VERIFYING, url: AUTH_URL });

      expect(screen.getByText('Completing sign-in…')).toBeInTheDocument();
      expect(screen.queryByLabelText('Redirect URL')).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Cancel' })).toBeInTheDocument();
    });

    it('shows why the backend refused the pasted address', async () => {
      sendMock.mockImplementation(async (type: string) =>
        type === MessageType.SUBMIT_MCP_OAUTH_CALLBACK_URL
          ? { status: 'error', error: 'Paste the full redirect address (http://… or https://…).' }
          : ackFor(type),
      );
      setup();
      await reachAwaitingCallback();

      fireEvent.change(screen.getByLabelText('Redirect URL'), { target: { value: 'localhost' } });
      fireEvent.click(screen.getByRole('button', { name: 'Submit' }));

      expect(await screen.findByRole('alert')).toHaveTextContent('Paste the full redirect address');
    });

    it('shows the rejection and the CLI text when the CLI refused the address', async () => {
      setup();
      await reachAwaitingCallback();
      await push({
        state: McpAuthenticationState.AWAITING_CALLBACK,
        url: AUTH_URL,
        error: 'State mismatch in redirect URL',
      });

      expect(screen.getByText(/That address was not accepted/)).toBeInTheDocument();
      expect(screen.getByText('State mismatch in redirect URL')).toBeInTheDocument();
      expect(screen.getByText(AUTH_URL)).toBeInTheDocument();
    });
  });

  describe('how a run ends', () => {
    it('shows success, refreshes the server list and closes with Close', async () => {
      const { invalidateQueries } = setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.SUCCEEDED, url: AUTH_URL });

      expect(screen.getByText('Signed in to aib spaced.')).toBeInTheDocument();
      await waitFor(() => expect(invalidateQueries).toHaveBeenCalledWith({ queryKey: ['mcp-servers'] }));

      fireEvent.click(screen.getByRole('button', { name: 'Close' }));
      expect(screen.queryByText('Signed in to aib spaced.')).not.toBeInTheDocument();
    });

    it('does not refresh the list for the other end states', async () => {
      const { invalidateQueries } = setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.FAILED, error: 'boom' });
      expect(invalidateQueries).not.toHaveBeenCalled();
    });

    it('shows the CLI failure text', async () => {
      setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.FAILED, error: 'invalid_grant', exitCode: 1 });

      expect(screen.getByText('Sign-in failed: invalid_grant')).toBeInTheDocument();
    });

    it('shows a plain failure when the CLI said nothing', async () => {
      setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.FAILED });

      expect(screen.getByText('Sign-in failed.')).toBeInTheDocument();
    });

    it.each([
      [McpAuthenticationState.CANCELLED, 'Sign-in cancelled.'],
      [McpAuthenticationState.TIMED_OUT, 'Sign-in timed out.'],
      [McpAuthenticationState.FAILED, 'Sign-in failed.'],
    ])('offers Try again after %s, which starts a fresh run', async (state, text) => {
      setup();
      await reachAwaitingCallback();
      await push({ state });

      expect(screen.getByText(text)).toBeInTheDocument();
      sendMock.mockClear();
      fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

      await screen.findByText('Starting sign-in…');
      expect(sentOfType(MessageType.AUTHENTICATE_MCP_SERVER)).toHaveLength(1);
      expect(screen.queryByText(text)).not.toBeInTheDocument();
    });
  });

  describe('when the panel cannot run the sign-in', () => {
    it('shows the terminal command when the backend has no PTY', async () => {
      sendMock.mockImplementation(async (type: string) =>
        type === MessageType.AUTHENTICATE_MCP_SERVER
          ? { status: 'terminal-required', command: `claude mcp login "${NAME}"` }
          : ackFor(type),
      );
      setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));

      expect(await screen.findByText(`claude mcp login "${NAME}"`)).toBeInTheDocument();
      expect(screen.getByText(/isn't available here/)).toBeInTheDocument();
      expect(screen.queryByText('Starting sign-in…')).not.toBeInTheDocument();
    });

    it('copies the terminal command', async () => {
      const writeText = stubClipboard();
      sendMock.mockImplementation(async (type: string) =>
        type === MessageType.AUTHENTICATE_MCP_SERVER
          ? { status: 'terminal-required', command: `claude mcp login "${NAME}"` }
          : ackFor(type),
      );
      setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));
      await screen.findByText(`claude mcp login "${NAME}"`);

      fireEvent.click(screen.getByRole('button', { name: 'Copy link' }));
      await waitFor(() => expect(writeText).toHaveBeenCalledWith(`claude mcp login "${NAME}"`));
    });

    it('can be closed to get the Authenticate button back', async () => {
      sendMock.mockImplementation(async (type: string) =>
        type === MessageType.AUTHENTICATE_MCP_SERVER
          ? { status: 'terminal-required', command: `claude mcp login "${NAME}"` }
          : ackFor(type),
      );
      setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));
      await screen.findByText(`claude mcp login "${NAME}"`);

      fireEvent.click(screen.getByRole('button', { name: 'Close' }));
      expect(screen.getByRole('button', { name: 'Authenticate' })).toBeInTheDocument();
    });

    it('shows the backend error from the ACK and lets the user retry', async () => {
      sendMock.mockImplementation(async (type: string) =>
        type === MessageType.AUTHENTICATE_MCP_SERVER ? { status: 'error', error: 'Missing name' } : ackFor(type),
      );
      setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));

      expect(await screen.findByText('Sign-in failed: Missing name')).toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    });

    it('shows a failed request as a sign-in error', async () => {
      sendMock.mockImplementation(async (type: string) => {
        if (type === MessageType.AUTHENTICATE_MCP_SERVER) throw new Error('Request timed out');
        return ackFor(type);
      });
      setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));

      expect(await screen.findByText('Sign-in failed: Request timed out')).toBeInTheDocument();
    });
  });

  describe('cancelling', () => {
    it('sends CANCEL_MCP_SERVER_AUTHENTICATION from the paste form', async () => {
      setup();
      await reachAwaitingCallback();

      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      await waitFor(() =>
        expect(sendMock).toHaveBeenCalledWith(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION, { name: NAME }),
      );
    });

    it('sends the cancel while verifying too', async () => {
      setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.VERIFYING });

      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      await waitFor(() => expect(sentOfType(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION)).toHaveLength(1));
    });

    it('marks the run cancelled itself when the backend no longer has it', async () => {
      sendMock.mockImplementation(async (type: string) =>
        type === MessageType.CANCEL_MCP_SERVER_AUTHENTICATION ? { status: 'ok', cancelled: false } : ackFor(type),
      );
      setup();
      await reachAwaitingCallback();

      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      expect(await screen.findByText('Sign-in cancelled.')).toBeInTheDocument();
    });

    it('lets the CANCELLED push stand when the backend did cancel', async () => {
      setup();
      await reachAwaitingCallback();
      fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
      await push({ state: McpAuthenticationState.CANCELLED });

      expect(screen.getByText('Sign-in cancelled.')).toBeInTheDocument();
    });
  });

  describe('leaving the panel', () => {
    it('cancels the run when unmounted while awaiting the redirect', async () => {
      const { unmount } = setup();
      await reachAwaitingCallback();
      sendMock.mockClear();

      unmount();

      expect(sendMock).toHaveBeenCalledWith(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION, { name: NAME });
    });

    it('cancels the run when unmounted while verifying', async () => {
      const { unmount } = setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.VERIFYING });
      sendMock.mockClear();

      unmount();

      expect(sentOfType(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION)).toHaveLength(1);
    });

    it.each([
      McpAuthenticationState.SUCCEEDED,
      McpAuthenticationState.FAILED,
      McpAuthenticationState.CANCELLED,
      McpAuthenticationState.TIMED_OUT,
    ])('does not cancel when unmounted after %s', async (state) => {
      const { unmount } = setup();
      await reachAwaitingCallback();
      await push({ state });
      sendMock.mockClear();

      unmount();

      expect(sentOfType(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION)).toHaveLength(0);
    });

    it('never cancels on a fresh mount, StrictMode double effects included', () => {
      const { unmount } = setup();
      unmount();

      expect(sentOfType(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION)).toHaveLength(0);
    });

    it('cancels a run whose ACK arrives after the panel is gone', async () => {
      let release!: (value: unknown) => void;
      sendMock.mockImplementation((type: string) =>
        type === MessageType.AUTHENTICATE_MCP_SERVER
          ? new Promise((resolve) => { release = resolve; })
          : Promise.resolve(ackFor(type)),
      );
      const { unmount } = setup();
      fireEvent.click(screen.getByRole('button', { name: 'Authenticate' }));
      unmount();
      sendMock.mockClear();

      await act(async () => { release({ status: 'started' }); });

      expect(sendMock).toHaveBeenCalledWith(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION, { name: NAME });
    });

    it('cancels the old server and clears the panel when another server takes its place', async () => {
      const { rerenderServer } = setup();
      await reachAwaitingCallback();
      sendMock.mockClear();

      rerenderServer(makeServer({ name: 'other' }));

      expect(sendMock).toHaveBeenCalledWith(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION, { name: NAME });
      expect(screen.queryByText(AUTH_URL)).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Authenticate' })).toBeInTheDocument();
    });
  });

  describe('losing the connection mid sign-in', () => {
    const INTERRUPTED = 'Sign-in was interrupted because the connection to AI Bridge was lost. Try again.';

    /** The socket drops and comes back; the panel re-renders on each change like the real useBridge makes it. */
    function dropAndRestoreConnection(rerenderServer: (s: McpServer) => void) {
      bridge.isConnected = false;
      rerenderServer(makeServer());
      bridge.isConnected = true;
      rerenderServer(makeServer());
    }

    it.each([
      ['waiting for the redirect', async () => { await reachAwaitingCallback(); }],
      ['verifying', async () => { await reachAwaitingCallback(); await push({ state: McpAuthenticationState.VERIFYING }); }],
      ['starting', async () => { await clickAuthenticate(); }],
    ])('shows a run that was %s as interrupted once the connection is back', async (_label, reach) => {
      const { rerenderServer } = setup();
      await reach();

      dropAndRestoreConnection(rerenderServer);

      expect(await screen.findByText(INTERRUPTED)).toBeInTheDocument();
      expect(screen.queryByText(AUTH_URL)).not.toBeInTheDocument();
      expect(screen.queryByText('Starting sign-in…')).not.toBeInTheDocument();
      expect(screen.queryByText(/Completing sign-in/)).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    });

    it('keeps showing the run while the connection is still down', async () => {
      const { rerenderServer } = setup();
      await reachAwaitingCallback();

      bridge.isConnected = false;
      rerenderServer(makeServer());

      expect(screen.getByText(AUTH_URL)).toBeInTheDocument();
      expect(screen.queryByText(INTERRUPTED)).not.toBeInTheDocument();
    });

    it('starts a fresh sign-in from Try again', async () => {
      const { rerenderServer } = setup();
      await reachAwaitingCallback();
      dropAndRestoreConnection(rerenderServer);
      await screen.findByText(INTERRUPTED);
      sendMock.mockClear();

      fireEvent.click(screen.getByRole('button', { name: 'Try again' }));

      expect(await screen.findByText('Starting sign-in…')).toBeInTheDocument();
      expect(sentOfType(MessageType.AUTHENTICATE_MCP_SERVER)).toHaveLength(1);
      expect(screen.queryByText(INTERRUPTED)).not.toBeInTheDocument();
    });

    it('does not ask the backend to cancel: the run died with the old connection', async () => {
      const { rerenderServer, unmount } = setup();
      await reachAwaitingCallback();
      sendMock.mockClear();

      dropAndRestoreConnection(rerenderServer);
      await screen.findByText(INTERRUPTED);
      unmount();

      expect(sentOfType(MessageType.CANCEL_MCP_SERVER_AUTHENTICATION)).toHaveLength(0);
    });

    it.each([
      McpAuthenticationState.SUCCEEDED,
      McpAuthenticationState.FAILED,
      McpAuthenticationState.CANCELLED,
      McpAuthenticationState.TIMED_OUT,
    ])('leaves a run that already ended as %s alone', async (state) => {
      const { rerenderServer } = setup();
      await reachAwaitingCallback();
      await push({ state });
      const before = document.body.textContent;

      dropAndRestoreConnection(rerenderServer);

      expect(screen.queryByText(INTERRUPTED)).not.toBeInTheDocument();
      expect(document.body.textContent).toBe(before);
    });

    it('leaves the Authenticate button alone when no sign-in was running', () => {
      const { rerenderServer } = setup();

      dropAndRestoreConnection(rerenderServer);

      expect(screen.queryByText(INTERRUPTED)).not.toBeInTheDocument();
      expect(screen.getByRole('button', { name: 'Authenticate' })).toBeInTheDocument();
    });

    it('does not interrupt a run that is connected throughout', async () => {
      const { rerenderServer } = setup();
      await reachAwaitingCallback();

      rerenderServer(makeServer());
      rerenderServer(makeServer());

      expect(screen.getByText(AUTH_URL)).toBeInTheDocument();
      expect(screen.queryByText(INTERRUPTED)).not.toBeInTheDocument();
    });
  });

  describe('pushes for other servers', () => {
    it('are ignored', async () => {
      setup();
      await clickAuthenticate();
      await push({ name: 'someone else', state: McpAuthenticationState.SUCCEEDED });

      expect(screen.getByText('Starting sign-in…')).toBeInTheDocument();
      expect(screen.queryByText(/Signed in to/)).not.toBeInTheDocument();
    });

    it('do not refresh the server list', async () => {
      const { invalidateQueries } = setup();
      await clickAuthenticate();
      await push({ name: 'someone else', state: McpAuthenticationState.SUCCEEDED });

      expect(invalidateQueries).not.toHaveBeenCalled();
    });
  });

  describe('signing out', () => {
    const connected = () => makeServer({ status: McpServerStatus.CONNECTED });

    it('confirms with the server name once the CLI signed out', async () => {
      const { props } = setup(connected());
      fireEvent.click(screen.getByRole('button', { name: 'Clear authentication' }));

      expect(await screen.findByText('Signed out of aib spaced.')).toBeInTheDocument();
      expect(props.onClearAuth).toHaveBeenCalledWith(NAME);
    });

    it('shows what went wrong when the sign-out failed', async () => {
      setup(connected(), { onClearAuth: vi.fn().mockRejectedValue(new Error('No stored credentials')) });
      fireEvent.click(screen.getByRole('button', { name: 'Clear authentication' }));

      expect(await screen.findByText('Sign-out failed: No stored credentials')).toBeInTheDocument();
    });

    // Regression: clearing the stored credentials left the previous run's success box
    // ("Signed in to …") on screen. While any panel is up the Authenticate CTA stays
    // hidden (`auth === null`), so a signed-out server offered no way back in.
    it('drops the previous "Signed in" panel so the Authenticate button comes back', async () => {
      const { props, rerenderServer } = setup();
      await reachAwaitingCallback();
      await push({ state: McpAuthenticationState.SUCCEEDED, url: AUTH_URL });
      // The list refreshes after the sign-in; its panel stays until it is dismissed.
      rerenderServer(connected());
      expect(screen.getByText('Signed in to aib spaced.')).toBeInTheDocument();

      fireEvent.click(screen.getByRole('button', { name: 'Clear authentication' }));

      expect(await screen.findByText('Signed out of aib spaced.')).toBeInTheDocument();
      expect(props.onClearAuth).toHaveBeenCalledWith(NAME);
      expect(screen.queryByText('Signed in to aib spaced.')).not.toBeInTheDocument();

      // The refresh that follows the sign-out reports the server as needing auth again.
      rerenderServer(makeServer({ status: McpServerStatus.NEEDS_AUTH }));
      expect(screen.getByRole('button', { name: 'Authenticate' })).toBeInTheDocument();
    });

    it('drops the old notice when another action starts', async () => {
      setup(connected());
      fireEvent.click(screen.getByRole('button', { name: 'Clear authentication' }));
      await screen.findByText('Signed out of aib spaced.');

      fireEvent.click(screen.getByRole('button', { name: 'Reconnect' }));
      await waitFor(() => expect(screen.queryByText('Signed out of aib spaced.')).not.toBeInTheDocument());
    });
  });
});

describe('useMcpServers sign-out', () => {
  beforeEach(() => {
    sendMock.mockReset();
    sendMock.mockImplementation(async (type: string) =>
      type === MessageType.GET_MCP_SERVERS ? { status: 'ok', servers: [] } : { status: 'ok', name: NAME, output: 'done' },
    );
  });

  function mount() {
    const client = createTestQueryClient();
    return renderHook(() => useMcpServers(), { wrapper: makeQueryWrapper(client) });
  }

  it('no longer exposes a GUI authenticate', async () => {
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect('authenticate' in result.current).toBe(false);
  });

  it('sends CLEAR_MCP_SERVER_AUTH with the name and working directory', async () => {
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));

    await act(async () => { await result.current.clearAuth(NAME); });

    expect(sendMock).toHaveBeenCalledWith(MessageType.CLEAR_MCP_SERVER_AUTH, { name: NAME, workingDir: '/work/proj' });
  });

  it('refreshes the server list after a successful sign-out', async () => {
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));
    const listCalls = () => sentOfType(MessageType.GET_MCP_SERVERS).length;
    const before = listCalls();

    await act(async () => { await result.current.clearAuth(NAME); });

    await waitFor(() => expect(listCalls()).toBeGreaterThan(before));
  });

  it('rejects with the CLI error when the sign-out fails', async () => {
    sendMock.mockImplementation(async (type: string) =>
      type === MessageType.GET_MCP_SERVERS
        ? { status: 'ok', servers: [] }
        : { status: 'error', error: 'No stored credentials' },
    );
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));

    await expect(act(async () => { await result.current.clearAuth(NAME); })).rejects.toThrow('No stored credentials');
  });

  it('rejects with a generic message when the backend gives no reason', async () => {
    sendMock.mockImplementation(async (type: string) =>
      type === MessageType.GET_MCP_SERVERS ? { status: 'ok', servers: [] } : { status: 'error' },
    );
    const { result } = mount();
    await waitFor(() => expect(result.current.loading).toBe(false));

    await expect(act(async () => { await result.current.clearAuth(NAME); })).rejects.toThrow('Sign-out failed');
  });
});
