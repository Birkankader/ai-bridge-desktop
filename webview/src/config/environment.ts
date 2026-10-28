import { ClientEnv } from '../shared';

// ── Build environment ──────────────────────────────────────────
export const isDev = () => import.meta.env.DEV;
export const isProd = () => import.meta.env.PROD;

// ── Runtime environment ──────────────────────────────────────────
// AI Bridge runs as one thing: a Tauri desktop app. A page opened anywhere else (a plain browser)
// has no host to talk to; main.tsx shows a notice there instead of starting.
//
// Cache: once the marker is seen it never goes away, so the first positive result is kept to
// guarantee the answer does not change mid-session. A negative result is not cached.
let _cachedRuntime: ClientEnv | null = null;

/**
 * True when the page is hosted by Tauri. Tauri injects `__TAURI_INTERNALS__` into every page it
 * hosts before the page's JS runs. It is what the IPC (`invoke`) and the window metadata read, so a
 * page without it cannot talk to the host at all.
 */
export function isDesktop(): boolean {
  if (_cachedRuntime === ClientEnv.DESKTOP) return true;
  if (typeof window !== 'undefined' && window.__TAURI_INTERNALS__ !== undefined) {
    _cachedRuntime = ClientEnv.DESKTOP;
    return true;
  }
  return false;
}

/** @internal test-only: reset cached runtime for isolation between test cases */
export function _resetRuntimeCache() {
  _cachedRuntime = null;
}

export function isMobile(): boolean {
  const userAgent = navigator.userAgent.toLowerCase();
  return /android|iphone|ipad|ipod/.test(userAgent);
}

/**
 * True when the client OS is macOS. Used to label the send-modifier as Cmd (⌘)
 * instead of Ctrl. Reads `navigator.platform`, falling back to the user-agent
 * string on engines that leave `platform` empty.
 */
export function isMac(): boolean {
  const platform = navigator.platform ?? '';
  if (platform) return platform.toUpperCase().includes('MAC');
  return /mac/i.test(navigator.userAgent);
}
