import { isMac } from '@/config/environment';

/** Width of the session rail at first open (readability brief, 30 Oct 2026). */
export const RAIL_WIDTH_PX = 264;

/** The rail can be resized between these widths; below the minimum it would be unreadable, above it the chat loses the room. */
export const RAIL_MIN_PX = 240;
export const RAIL_MAX_PX = 360;

/**
 * At this width and below the rail stops taking room from the conversation and
 * becomes a drawer over it (board 2A hides it altogether below 900px).
 */
export const NARROW_QUERY = '(max-width: 900px)';

/**
 * Asks the shell to show or hide the rail. Dispatched by the command palette's
 * "Toggle sidebar" item; the keyboard shortcut goes through the same event, so
 * there is one path from a request to the rail.
 */
export const TOGGLE_RAIL_EVENT = 'app-shell:toggle-rail';

/**
 * Where the settings page renders its navigation while it is open: the rail
 * keeps the element, and SettingsPage portals the page list and search into it.
 * One rail for the whole shell, so the width, the drawer and Ctrl+B are shared.
 */
export const SETTINGS_NAV_HOST_ID = 'app-shell-settings-nav';

/** The settings search field in that navigation, for Ctrl+K / `/resume` focus. */
export const SETTINGS_SEARCH_INPUT_ID = 'app-shell-settings-search';

/** The key binding for {@link TOGGLE_RAIL_EVENT}, as written on screen. */
export function toggleRailShortcutLabel(): string {
  return isMac() ? '⌘B' : 'Ctrl+B';
}

/** Whether a key event is the binding for {@link TOGGLE_RAIL_EVENT}: Ctrl+B, or Cmd+B on a Mac. */
export function isToggleRailShortcut(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && (e.key === 'b' || e.key === 'B');
}

/**
 * Asks the rail to start a new chat in this window. The key binding sends it
 * with `detail.handled === false`; the rail marks it handled when it is on
 * screen and able to (a project is open), and the binding falls back to opening
 * a window of its own when nobody did.
 */
export const NEW_CHAT_EVENT = 'app-shell:new-chat';

export interface NewChatEventDetail {
  handled: boolean;
}

/** The binding for {@link NEW_CHAT_EVENT}: Ctrl+N, or Cmd+N on a Mac, as written on the "New chat" row. */
export function newChatShortcutLabel(): string {
  return isMac() ? '⌘N' : 'Ctrl+N';
}

/** The hint the "New chat" row wears. */
export function newChatShortcutHint(): string {
  return newChatShortcutLabel();
}

/** Whether a key event is the binding for a new chat (no Shift: Ctrl+Shift+N opens a window). */
export function isNewChatShortcut(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && (e.key === 'n' || e.key === 'N');
}

/** Whether a key event is the binding for a new window: Ctrl+Shift+N, or Cmd+Shift+N. */
export function isNewWindowShortcut(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && e.shiftKey && !e.altKey && (e.key === 'n' || e.key === 'N');
}

/** The binding that puts the keyboard in the rail's chat search, as written on its row. */
export function searchShortcutLabel(): string {
  return isMac() ? '⌘K' : 'Ctrl+K';
}

/** Whether a key event is the binding for the rail's chat search: Ctrl+K, or Cmd+K on a Mac. */
export function isSearchShortcut(e: KeyboardEvent): boolean {
  return (e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && (e.key === 'k' || e.key === 'K');
}

const STORAGE_KEY = 'aibridge:shell:rail-collapsed';

/**
 * Whether the user left the rail collapsed. Kept in localStorage rather than in
 * the backend settings: it is a layout preference of this window's webview, not
 * data that should follow the user, and a window that cannot read it simply
 * opens with the rail showing.
 */
export function readRailCollapsed(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

export function persistRailCollapsed(collapsed: boolean): void {
  try {
    localStorage.setItem(STORAGE_KEY, collapsed ? '1' : '0');
  } catch {
    // ignore (quota exceeded, privacy mode)
  }
}

const WIDTH_STORAGE_KEY = 'aibridge:shell:rail-width';

/** A width inside the rail's allowed range, rounded to whole pixels. */
export function clampRailWidth(width: number): number {
  if (!Number.isFinite(width)) return RAIL_WIDTH_PX;
  return Math.min(RAIL_MAX_PX, Math.max(RAIL_MIN_PX, Math.round(width)));
}

/** The width the user last dragged, or the initial 264px when none was stored. */
export function readRailWidth(): number {
  try {
    const stored = Number(localStorage.getItem(WIDTH_STORAGE_KEY));
    return localStorage.getItem(WIDTH_STORAGE_KEY) === null ? RAIL_WIDTH_PX : clampRailWidth(stored);
  } catch {
    return RAIL_WIDTH_PX;
  }
}

export function persistRailWidth(width: number): void {
  try {
    localStorage.setItem(WIDTH_STORAGE_KEY, String(clampRailWidth(width)));
  } catch {
    // ignore (quota exceeded, privacy mode)
  }
}
