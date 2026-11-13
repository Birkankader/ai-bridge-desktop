import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/react';
import {
  CHUNK_RELOAD_COOLDOWN_MS,
  CHUNK_RELOAD_GUARD_KEY,
  ErrorBoundary,
  shouldAutoReloadAfterChunkError,
} from '../ErrorBoundary';
import { reportClientError } from '@/api/errorReporting';

vi.mock('@/api/errorReporting', () => ({ reportClientError: vi.fn() }));

const CHUNK_ERROR_MESSAGE = 'Failed to fetch dynamically imported module: /assets/x.js';

function Boom({ message }: { message: string }): never {
  throw new Error(message);
}

// React rethrows render errors to window as 'error' events in dev; the boundary handles them,
// so keep them from reaching the test runner as unhandled errors.
function swallowRenderError(event: ErrorEvent) {
  event.preventDefault();
}

const realLocation = window.location;
let reload: ReturnType<typeof vi.fn>;

beforeEach(() => {
  sessionStorage.clear();
  vi.mocked(reportClientError).mockClear();
  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.spyOn(console, 'warn').mockImplementation(() => {});
  window.addEventListener('error', swallowRenderError);
  reload = vi.fn();
  Object.defineProperty(window, 'location', {
    configurable: true,
    value: { ...window.location, reload },
  });
});

afterEach(() => {
  cleanup();
  window.removeEventListener('error', swallowRenderError);
  Object.defineProperty(window, 'location', { configurable: true, value: realLocation });
  vi.restoreAllMocks();
  sessionStorage.clear();
});

describe('shouldAutoReloadAfterChunkError', () => {
  const now = 10 * CHUNK_RELOAD_COOLDOWN_MS;

  it('allows the first reload and records the attempt', () => {
    expect(shouldAutoReloadAfterChunkError(sessionStorage, now)).toBe(true);
    expect(sessionStorage.getItem(CHUNK_RELOAD_GUARD_KEY)).toBe(String(now));
  });

  it('refuses a reload one minute after the previous one and leaves the stamp alone', () => {
    const stamp = String(now - 60_000);
    sessionStorage.setItem(CHUNK_RELOAD_GUARD_KEY, stamp);
    expect(shouldAutoReloadAfterChunkError(sessionStorage, now)).toBe(false);
    expect(sessionStorage.getItem(CHUNK_RELOAD_GUARD_KEY)).toBe(stamp);
  });

  it('allows a reload six minutes after the previous one and renews the stamp', () => {
    sessionStorage.setItem(CHUNK_RELOAD_GUARD_KEY, String(now - 6 * 60_000));
    expect(shouldAutoReloadAfterChunkError(sessionStorage, now)).toBe(true);
    expect(sessionStorage.getItem(CHUNK_RELOAD_GUARD_KEY)).toBe(String(now));
  });

  it('ignores a garbage stamp and reloads', () => {
    sessionStorage.setItem(CHUNK_RELOAD_GUARD_KEY, 'not-a-number');
    expect(shouldAutoReloadAfterChunkError(sessionStorage, now)).toBe(true);
  });

  it('ignores a stamp from the future (clock set back) instead of blocking reloads for good, and renews it', () => {
    sessionStorage.setItem(CHUNK_RELOAD_GUARD_KEY, String(now + 60_000));
    expect(shouldAutoReloadAfterChunkError(sessionStorage, now)).toBe(true);
    expect(sessionStorage.getItem(CHUNK_RELOAD_GUARD_KEY)).toBe(String(now));
  });

  it('never reloads when reading the stamp throws', () => {
    const storage = {
      getItem: vi.fn(() => {
        throw new Error('storage blocked');
      }),
      setItem: vi.fn(),
    };
    expect(shouldAutoReloadAfterChunkError(storage, now)).toBe(false);
    expect(storage.setItem).not.toHaveBeenCalled();
  });

  it('never reloads when the attempt cannot be recorded', () => {
    const storage = {
      getItem: vi.fn(() => null),
      setItem: vi.fn(() => {
        throw new Error('quota exceeded');
      }),
    };
    expect(shouldAutoReloadAfterChunkError(storage, now)).toBe(false);
  });

  it('never reloads without storage', () => {
    expect(shouldAutoReloadAfterChunkError(undefined, now)).toBe(false);
  });
});

describe('ErrorBoundary chunk-load handling', () => {
  it('reloads once on a chunk-load error and renders the fallback', () => {
    render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).toHaveBeenCalledTimes(1);
    expect(screen.getByText('Something went wrong.')).toBeInTheDocument();
    expect(sessionStorage.getItem(CHUNK_RELOAD_GUARD_KEY)).not.toBeNull();
  });

  it('does not reload again when the reloaded page crashes inside the cooldown', () => {
    const first = render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).toHaveBeenCalledTimes(1);
    first.unmount();

    // A reload keeps sessionStorage and starts a fresh React tree.
    render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).toHaveBeenCalledTimes(1);
    expect(screen.getByText('Something went wrong.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Reload window' })).toBeInTheDocument();
  });

  it('reloads again for a chunk error after the cooldown has passed', () => {
    sessionStorage.setItem(CHUNK_RELOAD_GUARD_KEY, String(Date.now() - CHUNK_RELOAD_COOLDOWN_MS - 1_000));
    render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it.each([
    'Importing a module script failed.',
    'error loading dynamically imported module: https://host/assets/x.js',
    'Loading chunk 42 failed.',
    'ChunkLoadError',
  ])('treats "%s" as a chunk-load error', (message) => {
    render(
      <ErrorBoundary>
        <Boom message={message} />
      </ErrorBoundary>,
    );
    expect(reload).toHaveBeenCalledTimes(1);
  });

  it('shows the error instead of reloading when sessionStorage throws', () => {
    vi.spyOn(window, 'sessionStorage', 'get').mockImplementation(() => {
      throw new DOMException('The operation is insecure.', 'SecurityError');
    });
    render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).not.toHaveBeenCalled();
    expect(screen.getByText('Something went wrong.')).toBeInTheDocument();
  });

  it('shows the error instead of reloading when sessionStorage methods throw', () => {
    vi.spyOn(window.sessionStorage, 'getItem').mockImplementation(() => {
      throw new Error('storage blocked');
    });
    render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).not.toHaveBeenCalled();
    expect(screen.getByText('Something went wrong.')).toBeInTheDocument();
  });

  it('does not reload for an ordinary render error and reports it', () => {
    render(
      <ErrorBoundary>
        <Boom message="Cannot read properties of undefined" />
      </ErrorBoundary>,
    );
    expect(reload).not.toHaveBeenCalled();
    expect(sessionStorage.getItem(CHUNK_RELOAD_GUARD_KEY)).toBeNull();
    expect(reportClientError).toHaveBeenCalledTimes(1);
    expect(reportClientError).toHaveBeenCalledWith(
      expect.objectContaining({ message: 'Cannot read properties of undefined' }),
      expect.objectContaining({ source: 'render' }),
    );
  });

  it('Reload window reloads even inside the cooldown (it is a user action)', () => {
    sessionStorage.setItem(CHUNK_RELOAD_GUARD_KEY, String(Date.now()));
    render(
      <ErrorBoundary>
        <Boom message={CHUNK_ERROR_MESSAGE} />
      </ErrorBoundary>,
    );
    expect(reload).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Reload window' }));
    expect(reload).toHaveBeenCalledTimes(1);
  });
});
