// webview/src/api/bridge/resolvePanelId.ts

import { getCurrentWindow } from '@tauri-apps/api/window';
import { isRemotePage } from '@/config/environment';
import { remoteClientId } from './remoteSession';

// Module-level in-memory id for a page whose window metadata cannot be read. Unique per JS context
// and stable across re-renders within one page load.
let mintedPanelId: string | null = null;

/**
 * Resolve a stable panelId identifying THIS window, used to route window-scoped host pushes
 * (NATIVE_DROP_ENTRIES and the like) back to the exact window.
 *
 * The window label: the host names every window it opens, and the label survives a reload, so it is
 * the stable id; it is also what the host itself calls the window. A page without window metadata
 * (Tauri not initialised for it) falls back to an id minted once per page load. A page on a paired
 * device has no window: the name of its connection, which survives a reload in the same way, is its id.
 */
export function resolvePanelId(): string {
  if (isRemotePage()) return `remote-${remoteClientId()}`;
  try {
    const label = getCurrentWindow().label;
    if (label) return label;
  } catch {
    // No window metadata (Tauri not initialised for this page): fall through to a minted id.
  }
  if (mintedPanelId) return mintedPanelId;
  mintedPanelId = crypto.randomUUID();
  return mintedPanelId;
}

/** @internal test-only: reset the minted panelId. */
export function _resetPanelIdCache(): void {
  mintedPanelId = null;
}
