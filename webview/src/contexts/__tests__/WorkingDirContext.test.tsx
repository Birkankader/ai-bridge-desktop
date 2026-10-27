import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, renderHook, screen } from '@testing-library/react';
import { MemoryRouter, useLocation, useNavigate, useNavigationType } from 'react-router-dom';
import { MessageType } from '@/shared';

const bridge = vi.hoisted(() => ({
  isConnected: true,
  send: vi.fn(),
  subscribe: vi.fn(),
  unsubscribe: vi.fn(),
  /** The IDE_ROOT handler the provider registered most recently. */
  ideRootHandler: null as null | ((message: IPCMessage) => void),
}));
const api = vi.hoisted(() => ({ setWorkingDir: vi.fn() }));

vi.mock('@/contexts/BridgeContext', () => ({
  // send/subscribe are the same function objects on every render, like the memoized hook.
  useBridgeContext: () => ({ isConnected: bridge.isConnected, send: bridge.send, subscribe: bridge.subscribe }),
}));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));

import { ROOT_UP_PARAM_KEY, WorkingDirProvider, useWorkingDir } from '../WorkingDirContext';

function Probe() {
  const { workingDirectory, rootDir, ideRoot, loadsChatData } = useWorkingDir();
  const location = useLocation();
  const navigationType = useNavigationType();
  const navigate = useNavigate();
  return (
    <>
      <button onClick={() => navigate('/sessions/new?workingDir=/c/d')}>switch directory</button>
      <span data-testid="navigationType">{navigationType}</span>
      <span data-testid="workingDirectory">{workingDirectory ?? 'null'}</span>
      <span data-testid="rootDir">{rootDir ?? 'null'}</span>
      <span data-testid="ideRoot">{ideRoot ?? 'null'}</span>
      <span data-testid="loadsChatData">{String(loadsChatData)}</span>
      <span data-testid="location">{location.pathname + location.search}</span>
    </>
  );
}

/**
 * The provider decides "am I on the project selector" from window.location, while the router owns the
 * rest. A real BrowserRouter keeps the two in step; here the test does.
 */
function renderAt(entry: string) {
  window.history.pushState({}, '', entry);
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <WorkingDirProvider>
        <Probe />
      </WorkingDirProvider>
    </MemoryRouter>,
  );
}

const text = (testId: string) => screen.getByTestId(testId).textContent;

function pushIdeRoot(ideRoot: unknown) {
  act(() => { bridge.ideRootHandler!({ type: MessageType.IDE_ROOT, payload: { ideRoot }, timestamp: 0 }); });
}

beforeEach(() => {
  bridge.isConnected = true;
  bridge.send.mockReset().mockResolvedValue({ status: 'ok' });
  bridge.unsubscribe.mockReset();
  bridge.ideRootHandler = null;
  bridge.subscribe.mockReset().mockImplementation((_type: string, handler: (message: IPCMessage) => void) => {
    bridge.ideRootHandler = handler;
    return bridge.unsubscribe;
  });
  api.setWorkingDir.mockReset();
});

afterEach(() => {
  cleanup();
  window.history.pushState({}, '', '/');
  vi.restoreAllMocks();
});

describe('WorkingDirProvider - working directory from the URL', () => {
  it('strips trailing slashes (the native folder dialog appends one) and hands the result to the API', () => {
    renderAt('/sessions/new?workingDir=/a/b/');

    expect(text('workingDirectory')).toBe('/a/b');
    expect(api.setWorkingDir).toHaveBeenCalledWith('/a/b');
  });

  it('strips repeated trailing slashes too', () => {
    renderAt('/sessions/new?workingDir=%2Fa%2Fb%2F%2F');

    expect(text('workingDirectory')).toBe('/a/b');
  });

  it('keeps the filesystem root as "/" instead of collapsing it to an empty path', () => {
    renderAt('/sessions/new?workingDir=%2F');

    expect(text('workingDirectory')).toBe('/');
  });

  it('has no working directory without the parameter, and does not touch the API', () => {
    renderAt('/');

    expect(text('workingDirectory')).toBe('null');
    expect(text('rootDir')).toBe('null');
    expect(api.setWorkingDir).not.toHaveBeenCalled();
  });
});

describe('WorkingDirProvider - rootDir', () => {
  it('equals the working directory when the URL carries no ascent', () => {
    renderAt('/sessions/new?workingDir=/a/b/c');

    expect(text('rootDir')).toBe('/a/b/c');
  });

  it('ascends by the rootUp parameter: the anchor is an ancestor of the session directory', () => {
    renderAt(`/sessions/new?workingDir=/a/b/c&${ROOT_UP_PARAM_KEY}=1`);

    expect(text('workingDirectory')).toBe('/a/b/c');
    expect(text('rootDir')).toBe('/a/b');
  });

  it('ascends several levels and stops at the filesystem root', () => {
    renderAt(`/sessions/new?workingDir=/a/b/c&${ROOT_UP_PARAM_KEY}=2`);
    expect(text('rootDir')).toBe('/a');
    cleanup();

    renderAt(`/sessions/new?workingDir=/a/b/c&${ROOT_UP_PARAM_KEY}=99`);
    expect(text('rootDir')).toBe('/a');
  });

  it('ignores a malformed ascent', () => {
    renderAt(`/sessions/new?workingDir=/a/b/c&${ROOT_UP_PARAM_KEY}=banana`);

    expect(text('rootDir')).toBe('/a/b/c');
  });
});

describe('WorkingDirProvider - IDE root', () => {
  it('asks for the IDE root with the working directory once connected', () => {
    renderAt('/sessions/new?workingDir=/a/b');

    expect(bridge.send).toHaveBeenCalledExactlyOnceWith(MessageType.GET_IDE_ROOT, { workingDir: '/a/b' });
    expect(bridge.subscribe).toHaveBeenCalledWith(MessageType.IDE_ROOT, expect.any(Function));
  });

  // Only the chat's working-directory dropdown reads the IDE root.
  it.each(['/', '/diff/toolu_1?workingDir=/a/b'])('asks nothing on a screen without a chat (%s)', (entry) => {
    renderAt(entry);

    expect(text('loadsChatData')).toBe('false');
    expect(bridge.send).not.toHaveBeenCalled();
    expect(bridge.subscribe).not.toHaveBeenCalled();
  });

  it.each(['/sessions/new?workingDir=/a/b', '/session-panel?workingDir=/a/b', '/settings/general?workingDir=/a/b'])(
    'loads chat data where a chat, its list or its settings are shown (%s)',
    (entry) => {
      renderAt(entry);

      expect(text('loadsChatData')).toBe('true');
    },
  );

  it('does not ask, nor subscribe, while the bridge is disconnected', () => {
    bridge.isConnected = false;

    renderAt('/sessions/new?workingDir=/a/b');

    expect(bridge.send).not.toHaveBeenCalled();
    expect(bridge.subscribe).not.toHaveBeenCalled();
  });

  it('asks as soon as the bridge connects', () => {
    bridge.isConnected = false;
    const view = renderAt('/sessions/new?workingDir=/a/b');
    expect(bridge.send).not.toHaveBeenCalled();

    bridge.isConnected = true;
    view.rerender(
      <MemoryRouter initialEntries={['/sessions/new?workingDir=/a/b']}>
        <WorkingDirProvider>
          <Probe />
        </WorkingDirProvider>
      </MemoryRouter>,
    );

    expect(bridge.send).toHaveBeenCalledExactlyOnceWith(MessageType.GET_IDE_ROOT, { workingDir: '/a/b' });
  });

  it('starts without an IDE root, then follows what the IDE pushes', () => {
    renderAt('/sessions/new?workingDir=/a/b');
    expect(text('ideRoot')).toBe('null');

    pushIdeRoot('/a');
    expect(text('ideRoot')).toBe('/a');

    pushIdeRoot('/other');
    expect(text('ideRoot')).toBe('/other');
  });

  it('treats an empty push (browser host: no ancestor cap) as no IDE root', () => {
    renderAt('/sessions/new?workingDir=/a/b');
    pushIdeRoot('/a');
    expect(text('ideRoot')).toBe('/a');

    pushIdeRoot('');

    expect(text('ideRoot')).toBe('null');
  });

  it.each([null, undefined, 42, {}])('treats a non-string push (%j) as no IDE root', value => {
    renderAt('/sessions/new?workingDir=/a/b');
    pushIdeRoot('/a');

    pushIdeRoot(value);

    expect(text('ideRoot')).toBe('null');
  });

  it('keeps the current IDE root and swallows the failure (logged, not an unhandled rejection) when GET_IDE_ROOT fails', async () => {
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => {});
    bridge.send.mockRejectedValue(new Error('Bridge disconnected'));
    renderAt('/sessions/new?workingDir=/a/b');
    pushIdeRoot('/a');

    await vi.waitFor(() => expect(warned).toHaveBeenCalledWith(expect.stringContaining('GET_IDE_ROOT failed'), expect.any(Error)));
    // An unhandled rejection would surface on a later turn of the event loop, and vitest fails the run on one.
    await new Promise(resolve => setTimeout(resolve, 0));

    expect(text('ideRoot')).toBe('/a');
  });

  it('stops listening on unmount', () => {
    const view = renderAt('/sessions/new?workingDir=/a/b');
    expect(bridge.unsubscribe).not.toHaveBeenCalled();

    view.unmount();

    expect(bridge.unsubscribe).toHaveBeenCalledOnce();
  });

  it('re-asks for the new directory when the URL changes, and the old listener stops writing', () => {
    renderAt('/sessions/new?workingDir=/a/b');
    const staleHandler = bridge.ideRootHandler!;
    bridge.send.mockClear();

    fireEvent.click(screen.getByText('switch directory'));

    expect(text('workingDirectory')).toBe('/c/d');
    expect(bridge.unsubscribe).toHaveBeenCalledOnce();
    expect(bridge.send).toHaveBeenCalledExactlyOnceWith(MessageType.GET_IDE_ROOT, { workingDir: '/c/d' });
    expect(bridge.ideRootHandler).not.toBe(staleHandler);

    act(() => { staleHandler({ type: MessageType.IDE_ROOT, payload: { ideRoot: '/stale' }, timestamp: 0 }); });
    expect(text('ideRoot')).toBe('null');

    pushIdeRoot('/c');
    expect(text('ideRoot')).toBe('/c');
  });
});

describe('WorkingDirProvider - routing guard', () => {
  it('sends a page without a working directory back to the project selector once connected', () => {
    renderAt('/sessions/new');

    expect(text('location')).toBe('/');
  });

  it('replaces the history entry instead of stacking one, so Back does not bounce the user forward again', () => {
    renderAt('/sessions/new');

    expect(text('location')).toBe('/');
    expect(text('navigationType')).toBe('REPLACE');
  });

  it('waits for the connection before redirecting', () => {
    bridge.isConnected = false;

    renderAt('/sessions/new');

    expect(text('location')).toBe('/sessions/new');
  });

  it('leaves a page that has a working directory alone', () => {
    renderAt('/sessions/new?workingDir=/a/b');

    expect(text('location')).toBe('/sessions/new?workingDir=/a/b');
  });

  it('moves the project selector on to a new session when a working directory is chosen', () => {
    renderAt('/?workingDir=%2Fa%2Fb');

    expect(text('location')).toBe('/sessions/new?workingDir=%2Fa%2Fb');
    expect(text('navigationType')).toBe('PUSH');
  });

  it('leaves the project selector alone while there is no working directory', () => {
    renderAt('/');

    expect(text('location')).toBe('/');
  });
});

describe('useWorkingDir', () => {
  it('throws a clear error outside a provider', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    // React re-reports a render error as a window 'error' event; the throw below is the expectation.
    const swallow = (event: ErrorEvent) => event.preventDefault();
    window.addEventListener('error', swallow);
    try {
      expect(() => renderHook(() => useWorkingDir())).toThrow('useWorkingDir must be used within a WorkingDirProvider');
    } finally {
      window.removeEventListener('error', swallow);
    }
  });
});
