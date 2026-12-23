import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, renderHook, screen } from '@testing-library/react';
import { MemoryRouter, useLocation, useNavigate, useNavigationType } from 'react-router-dom';

const bridge = vi.hoisted(() => ({
  isConnected: true,
  send: vi.fn(),
  subscribe: vi.fn(),
  unsubscribe: vi.fn(),
}));
const api = vi.hoisted(() => ({ setWorkingDir: vi.fn() }));

vi.mock('@/contexts/BridgeContext', () => ({
  // send/subscribe are the same function objects on every render, like the memoized hook.
  useBridgeContext: () => ({ isConnected: bridge.isConnected, send: bridge.send, subscribe: bridge.subscribe }),
}));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));

import { ROOT_UP_PARAM_KEY, WorkingDirProvider, useWorkingDir } from '../WorkingDirContext';

function Probe() {
  const { workingDirectory, rootDir, loadsChatData } = useWorkingDir();
  const location = useLocation();
  const navigationType = useNavigationType();
  const navigate = useNavigate();
  return (
    <>
      <button onClick={() => navigate('/sessions/new?workingDir=/c/d')}>switch directory</button>
      {/* window.location follows by hand: the provider reads it, and a MemoryRouter does not move it. */}
      <button onClick={() => { window.history.pushState({}, '', '/settings/mcp'); navigate('/settings/mcp'); }}>open settings</button>
      <button onClick={() => { window.history.pushState({}, '', '/sessions/new'); navigate('/sessions/new'); }}>open chat</button>
      <span data-testid="navigationType">{navigationType}</span>
      <span data-testid="workingDirectory">{workingDirectory ?? 'null'}</span>
      <span data-testid="rootDir">{rootDir ?? 'null'}</span>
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

beforeEach(() => {
  bridge.isConnected = true;
  bridge.send.mockReset().mockResolvedValue({ status: 'ok' });
  bridge.unsubscribe.mockReset();
  bridge.subscribe.mockReset().mockReturnValue(bridge.unsubscribe);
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

describe('WorkingDirProvider - the host', () => {
  it('asks the host nothing and listens to nothing of its own', () => {
    renderAt('/sessions/new?workingDir=/a/b');

    expect(bridge.send).not.toHaveBeenCalled();
    expect(bridge.subscribe).not.toHaveBeenCalled();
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

  it.each(['/settings/general', '/settings/mcp', '/voice-control', '/dictation'])('leaves %s alone without a working directory: it needs no project', (path) => {
    renderAt(path);

    expect(text('location')).toBe(path);
    expect(text('workingDirectory')).toBe('null');
  });

  it('lets the project selector open settings, and stays there', () => {
    renderAt('/');

    fireEvent.click(screen.getByText('open settings'));

    expect(text('location')).toBe('/settings/mcp');
  });

  it('still sends a chat page without a working directory back to the project selector after settings were open', () => {
    renderAt('/settings/general');

    fireEvent.click(screen.getByText('open chat'));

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
