import { ClientEnv } from '../shared';

// ── Build environment ──────────────────────────────────────────
export const isDev = () => import.meta.env.DEV;
export const isProd = () => import.meta.env.PROD;

// ── Runtime environment ──────────────────────────────────────────
// Cache: iterating getOwnPropertyNames(window) has a cost, so the first
// detection result is cached to guarantee the environment doesn't change mid-session
let _cachedRuntime: ClientEnv | null = null;

export function detectRuntime(): ClientEnv {
  // Reuse the cache once JETBRAINS is confirmed (only definite positive results are cached)
  if (_cachedRuntime === ClientEnv.JETBRAINS) return _cachedRuntime;

  if (typeof window !== 'undefined') {
    // Signal 1: marker Kotlin injects in onLoadStart, before the page's JS runs
    if (window.__JCEF__ === true) {
      _cachedRuntime = ClientEnv.JETBRAINS;
      return ClientEnv.JETBRAINS;
    }
    // Signal 2: registering a JBCefJSQuery automatically injects non-enumerable cefQuery_* functions into window
    const hasCefQuery = Object.getOwnPropertyNames(window).some(key => key.startsWith('cefQuery_'));
    if (hasCefQuery) {
      _cachedRuntime = ClientEnv.JETBRAINS;
      return ClientEnv.JETBRAINS;
    }
  }

  // BROWSER is not cached — the JCEF marker may be injected later, so allow re-detection
  return ClientEnv.BROWSER;
}

export const isJetBrains = () => detectRuntime() === ClientEnv.JETBRAINS;
export const isBrowser = () => detectRuntime() === ClientEnv.BROWSER;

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
 * instead of Ctrl. Browser-only (no SSR): reads `navigator.platform`, falling
 * back to the user-agent string on engines that leave `platform` empty.
 */
export function isMac(): boolean {
  const platform = navigator.platform ?? '';
  if (platform) return platform.toUpperCase().includes('MAC');
  return /mac/i.test(navigator.userAgent);
}

// ── IDE theme ─────────────────────────────────────────
// Only meaningful in the JetBrains JCEF environment. Kotlin injects the LAF value into
// window.__IDE_THEME__ at page load, and dispatches an 'ide-theme-changed' event when the LAF changes.

/** Returns the IDE LAF theme hint if available, otherwise null. */
export function getIdeTheme(): 'dark' | 'light' | null {
  if (typeof window === 'undefined') return null;
  const v = window.__IDE_THEME__;
  return v === 'dark' || v === 'light' ? v : null;
}

/** Subscribe to IDE LAF changes. Returns an unsubscribe function. */
export function subscribeIdeTheme(cb: () => void): () => void {
  if (typeof window === 'undefined') return () => { /* no-op */ };
  window.addEventListener('ide-theme-changed', cb);
  return () => window.removeEventListener('ide-theme-changed', cb);
}
