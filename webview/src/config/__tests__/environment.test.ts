import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ClientEnv } from '../../shared';
import { _resetRuntimeCache, isDesktop } from '../environment';

type Markers = { __TAURI_INTERNALS__?: unknown };
const markers = () => window as unknown as Markers;

function clearMarkers(): void {
  delete markers().__TAURI_INTERNALS__;
  _resetRuntimeCache();
}

beforeEach(clearMarkers);
afterEach(clearMarkers);

describe('runtime detection', () => {
  it('is not the desktop app when no host marker is present', () => {
    expect(isDesktop()).toBe(false);
  });

  it('is the desktop app when Tauri has injected __TAURI_INTERNALS__', () => {
    markers().__TAURI_INTERNALS__ = { metadata: {} };

    expect(isDesktop()).toBe(true);
    expect(ClientEnv.DESKTOP).toBe('desktop');
  });

  it('counts any value of the marker, since only its presence is tested', () => {
    markers().__TAURI_INTERNALS__ = {};

    expect(isDesktop()).toBe(true);
  });

  it('does not change its mind once it has found the desktop app', () => {
    markers().__TAURI_INTERNALS__ = {};
    expect(isDesktop()).toBe(true);

    delete markers().__TAURI_INTERNALS__;

    expect(isDesktop()).toBe(true);
  });

  it('a negative result is not cached, so a marker injected late is still found', () => {
    expect(isDesktop()).toBe(false);

    markers().__TAURI_INTERNALS__ = {};

    expect(isDesktop()).toBe(true);
  });

  it('has desktop as its only environment', () => {
    expect(Object.values(ClientEnv)).toEqual(['desktop']);
  });
});
