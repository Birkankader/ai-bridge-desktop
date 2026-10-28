import { afterEach, describe, expect, it, vi } from 'vitest';
import { _resetRuntimeCache } from '@/config/environment';
import { isUserAway } from '../isUserAway';

const markers = () => window as unknown as { __TAURI_INTERNALS__?: unknown };

function setHidden(hidden: boolean) {
  Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });
}

afterEach(() => {
  setHidden(false);
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
  vi.restoreAllMocks();
});

describe('isUserAway', () => {
  it('a hidden page is away', () => {
    setHidden(true);
    expect(isUserAway()).toBe(true);
  });

  it('a visible but unfocused window IS away in the desktop app', () => {
    markers().__TAURI_INTERNALS__ = {};
    _resetRuntimeCache();
    setHidden(false);
    vi.spyOn(document, 'hasFocus').mockReturnValue(false);

    expect(isUserAway()).toBe(true);
  });

  it('a focused desktop window is not away', () => {
    markers().__TAURI_INTERNALS__ = {};
    _resetRuntimeCache();
    setHidden(false);
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);

    expect(isUserAway()).toBe(false);
  });
});
