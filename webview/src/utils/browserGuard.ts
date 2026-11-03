/**
 * The guards that keep the desktop WebView from behaving like a browser tab.
 *
 * Production builds only do not need a menu bar removed: WebView2 has no UI, but
 * its keyboard accelerators still work (reload, view source, find, save, print
 * preview, DevTools, zoom). A desktop app has its own meaning for some of them —
 * Ctrl+P and Ctrl+Shift+P open the composer's panels, Ctrl+F and F3 are find in
 * chat (`pages/ChatPage/find`), and Ctrl+plus/minus/0 drive the app's zoom — so
 * those are left to the app and only the browser's own reaction is cancelled
 * here. A key the page needs (Ctrl+A/C/V/X/Z, every plain
 * key) is never swallowed: this module names the browser keys, not a blanket
 * "no keys while Ctrl is held".
 *
 * Dev builds keep the reload and page-menu keys, so the developer can work on
 * the page the way they always could.
 */

import { isDev } from '@/config/environment';

/** The key facts the guards read; a real `KeyboardEvent` has them all. */
type GuardKey = Pick<KeyboardEvent, 'key' | 'code' | 'ctrlKey' | 'metaKey' | 'shiftKey'>;

/** Keys whose browser meaning is never wanted, with or without a modifier. */
const FUNCTION_KEYS = new Set(['F3', 'F5', 'F7']);

/**
 * Ctrl/Cmd + these letters is a browser action: reload, view source, caret
 * browsing, downloads, history, open, save, find. Ctrl+C alone is copy and is
 * deliberately absent (only Ctrl+Shift+C, inspect, is here).
 */
const CTRL_KEYS = new Set(['r', 'u', 'g', 'j', 'h', 'o', 's', 'f']);
/** Ctrl/Cmd + Shift + these letters: DevTools and page source. */
const CTRL_SHIFT_KEYS = new Set(['i', 'j', 'c']);

/** Whether [event] is a browser accelerator the app must not let through. */
export function isBrowserShortcut(event: Pick<GuardKey, 'key' | 'ctrlKey' | 'metaKey' | 'shiftKey'>): boolean {
  if (FUNCTION_KEYS.has(event.key)) return true;
  if (!(event.ctrlKey || event.metaKey)) return false;
  const key = event.key.toLowerCase();
  return CTRL_KEYS.has(key) || (event.shiftKey && CTRL_SHIFT_KEYS.has(key));
}

/** Ctrl/Cmd + plus, minus or 0: the browser's zoom, which the app replaces with its own. */
export function isBrowserZoomKey(event: Pick<GuardKey, 'key' | 'code' | 'ctrlKey' | 'metaKey'>): boolean {
  if (!(event.ctrlKey || event.metaKey)) return false;
  return ['+', '=', '-', '_', '0'].includes(event.key) || ['NumpadAdd', 'NumpadSubtract', 'Numpad0'].includes(event.code);
}

/** Whether the guard cancels this keydown: a browser accelerator or a browser zoom key. */
export function blocksBrowserDefault(event: GuardKey): boolean {
  return isBrowserShortcut(event) || isBrowserZoomKey(event);
}

/**
 * Whether the key is going to the user's own terminal panel. A terminal owns its
 * keys: Ctrl+Shift+C/V are copy and paste there (which the browser guard also
 * names as DevTools), and Ctrl+C alone is a signal to the program, not the page's
 * copy. The panel marks itself with `data-terminal-panel`.
 */
export function isTerminalTarget(target: EventTarget | null): boolean {
  return target instanceof Element && target.closest('[data-terminal-panel]') !== null;
}

/**
 * Install the guards on the document. Returns the cleanup.
 *
 * Ctrl + wheel is a browser zoom too. It is blocked by a non-passive wheel
 * listener that exists only while Ctrl is held: a listener that is always
 * attached would make every scroll wait for the main thread (issue #267), and a
 * wheel event is the only gesture Ctrl turns into zoom.
 */
export function installBrowserGuards(): () => void {
  const onKeyDown = (event: KeyboardEvent) => {
    if (isDev()) return;
    // The terminal panel's keys belong to the shell, including Ctrl+Shift+C/V.
    if (isTerminalTarget(event.target)) return;
    if (isBrowserShortcut(event) || isBrowserZoomKey(event)) {
      event.preventDefault();
    }
  };

  let removeWheel: (() => void) | null = null;
  const blockCtrlWheel = (event: WheelEvent) => {
    if (event.ctrlKey) event.preventDefault();
  };
  const attachWheel = () => {
    if (removeWheel) return;
    window.addEventListener('wheel', blockCtrlWheel, { capture: true, passive: false });
    removeWheel = () => {
      window.removeEventListener('wheel', blockCtrlWheel, { capture: true });
      removeWheel = null;
    };
  };
  const detachWheel = () => removeWheel?.();
  const onKey = (event: KeyboardEvent) => {
    if (event.key === 'Control' || event.key === 'Meta') attachWheel();
  };
  const onKeyUp = (event: KeyboardEvent) => {
    if (event.key === 'Control' || event.key === 'Meta') detachWheel();
  };

  // A file dropped anywhere but the composer must never navigate the window to
  // it. Text and selections dragged inside the page (a chip into the composer)
  // are the page's own: they stay untouched.
  const noFileDrop = (event: DragEvent) => {
    const files = event.dataTransfer?.types.includes('Files') ?? false;
    if (files) event.preventDefault();
  };

  document.addEventListener('keydown', onKeyDown, true);
  document.addEventListener('keydown', onKey, true);
  document.addEventListener('keyup', onKeyUp, true);
  window.addEventListener('blur', detachWheel);
  document.addEventListener('dragover', noFileDrop);
  document.addEventListener('drop', noFileDrop);
  return () => {
    document.removeEventListener('keydown', onKeyDown, true);
    document.removeEventListener('keydown', onKey, true);
    document.removeEventListener('keyup', onKeyUp, true);
    window.removeEventListener('blur', detachWheel);
    document.removeEventListener('dragover', noFileDrop);
    document.removeEventListener('drop', noFileDrop);
    detachWheel();
  };
}
