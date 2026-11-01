import { topLayerDepth } from '@/components/Dialog';

/**
 * A key binding that puts the keyboard in the composer and opens one of its two
 * panels: `@` for a file, `/` for a command.
 *
 * The request travels as an event because the key is pressed at the window,
 * where the composer may not be mounted (a settings page). The composer reads
 * the request when it mounts as well, so a press that first navigates back to
 * the chat still lands.
 */
export type ComposerPanel = 'mention' | 'slash';

export const OPEN_COMPOSER_PANEL_EVENT = 'composer:open-panel';

let pending: ComposerPanel | null = null;

/** Ask for the composer to focus and open [panel]. */
export function requestComposerPanel(panel: ComposerPanel): void {
  pending = panel;
  window.dispatchEvent(new CustomEvent(OPEN_COMPOSER_PANEL_EVENT));
}

/** The request waiting for the composer, once. */
export function takeComposerPanelRequest(): ComposerPanel | null {
  const request = pending;
  pending = null;
  return request;
}

function isMac(): boolean {
  return typeof navigator !== 'undefined' && navigator.platform.toUpperCase().includes('MAC');
}

/** How the shortcut is written where shortcuts are listed. */
export function composerPanelShortcutLabel(panel: ComposerPanel): string {
  const modifier = isMac() ? '⌘' : 'Ctrl+';
  return panel === 'mention' ? `${modifier}P` : `${modifier}Shift+P`;
}

/** Ctrl+P / ⌘P: open the file picker. */
export function isMentionPanelShortcut(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && (e.key === 'p' || e.key === 'P');
}

/** Ctrl+Shift+P / ⌘Shift+P: open the command panel. */
export function isCommandPanelShortcut(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey && (e.key === 'p' || e.key === 'P');
}

/**
 * The panel a key event asks for, or null. Nothing is answered while a dialog
 * or a menu is open: there the key belongs to whatever the reader is doing
 * (Ctrl+Shift+P is a text command in several editors).
 */
export function composerPanelShortcutFor(e: KeyboardEvent): ComposerPanel | null {
  if (topLayerDepth() > 0) return null;
  if (isCommandPanelShortcut(e)) return 'slash';
  if (isMentionPanelShortcut(e)) return 'mention';
  return null;
}
