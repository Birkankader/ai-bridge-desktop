/**
 * Which bottom panel is open, and how tall each one is.
 *
 * A tiny external store rather than a React context: the ⋮ menu in the top
 * bar and the panels at the foot of the chat are far apart in the tree, and a
 * context provider around both would have to be mounted above the whole chat
 * page. This mirrors the rail's own `railState` for the same reason.
 *
 * Heights are per window (the window label is the identity), because two windows
 * may be different sizes and the same 320px panel is not right for both.
 */
import { useSyncExternalStore } from 'react';
import { resolvePanelId } from '@/api/bridge/resolvePanelId';

export type BottomPanelId = 'changes' | 'canvas' | 'notes' | 'terminal' | 'files' | 'git' | 'preview';

/** The narrowest and tallest a panel may be dragged. */
export const PANEL_MIN_PX = 120;
export const PANEL_MAX_PX = 640;
export const PANEL_DEFAULT_PX = 260;

const ALL_CLOSED: Record<BottomPanelId, boolean> = { changes: false, canvas: false, notes: false, terminal: false, files: false, git: false, preview: false };

let open: Record<BottomPanelId, boolean> = ALL_CLOSED;
const listeners = new Set<() => void>();

function notify() {
  for (const listener of listeners) listener();
}

export function subscribePanels(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function isPanelOpen(id: BottomPanelId): boolean {
  return open[id];
}

/** Opening one panel closes the other: the chat has one foot, not two. */
export function setPanelOpen(id: BottomPanelId, value: boolean): void {
  const next = value ? { ...ALL_CLOSED, [id]: true } : { ...open, [id]: false };
  if (Object.keys(next).every((key) => next[key as BottomPanelId] === open[key as BottomPanelId])) return;
  open = next;
  if (value) lastOpened = id;
  notify();
}

/**
 * The panels, in the order of the side dock's tabs: what the conversation changed comes first, then
 * what the user writes with the agent (the canvas) and keeps (the notes).
 */
export const PANEL_IDS: BottomPanelId[] = ['changes', 'canvas', 'notes', 'terminal', 'files', 'git', 'preview'];

/** The element ids that tie a side dock tab to its panel (`aria-controls`); a document has one chat page. */
export const sideDockTabId = (id: BottomPanelId): string => `side-dock-tab-${id}`;
export const sideDockPanelId = (id: BottomPanelId): string => `side-dock-panel-${id}`;

/** The panel that was open last, which the header's panel button opens again. */
let lastOpened: BottomPanelId = 'terminal';

/** The panel that is open, or null. */
export function openPanel(): BottomPanelId | null {
  return PANEL_IDS.find((id) => open[id]) ?? null;
}

export function useOpenPanel(): BottomPanelId | null {
  return useSyncExternalStore(subscribePanels, openPanel);
}

/** Close the open panel, or open the one that was open last. */
export function toggleLastPanel(): void {
  if (openPanel()) closePanels();
  else setPanelOpen(lastOpened, true);
}

/**
 * Where the panels are: beside the chat, on its inline end, with a tab for each (`right`), or at
 * its foot, one at a time (`bottom`). The window's own choice, kept across restarts; a window
 * that has made none uses the side.
 */
export type PanelDock = 'right' | 'bottom';

const dockKey = () => `aibridge:panel:dock:${resolvePanelId()}`;
const sideWidthKey = () => `aibridge:panel:sideWidth:${resolvePanelId()}`;

export const SIDE_MIN_PX = 320;
export const SIDE_MAX_PX = 960;
export const SIDE_DEFAULT_PX = 480;

function readDock(): PanelDock {
  try {
    return window.localStorage.getItem(dockKey()) === 'bottom' ? 'bottom' : 'right';
  } catch {
    return 'right';
  }
}

let dock: PanelDock | null = null;

export function panelDock(): PanelDock {
  dock ??= readDock();
  return dock;
}

export function setPanelDock(next: PanelDock): void {
  if (panelDock() === next) return;
  dock = next;
  try {
    window.localStorage.setItem(dockKey(), next);
  } catch {
    // A window that cannot store the choice keeps it until it closes.
  }
  notify();
}

export function usePanelDock(): PanelDock {
  return useSyncExternalStore(subscribePanels, panelDock);
}

export function clampSideWidth(value: number): number {
  if (!Number.isFinite(value)) return SIDE_DEFAULT_PX;
  return Math.min(SIDE_MAX_PX, Math.max(SIDE_MIN_PX, Math.round(value)));
}

let sideWidth: number | null = null;

export function sidePanelWidth(): number {
  if (sideWidth === null) {
    try {
      const stored = window.localStorage.getItem(sideWidthKey());
      sideWidth = stored === null ? SIDE_DEFAULT_PX : clampSideWidth(Number(stored));
    } catch {
      sideWidth = SIDE_DEFAULT_PX;
    }
  }
  return sideWidth;
}

/** The side dock's width while it is dragged; [persist] when the drag ends. */
export function setSidePanelWidth(value: number, persist: boolean): void {
  const next = clampSideWidth(value);
  if (persist) {
    try {
      window.localStorage.setItem(sideWidthKey(), String(next));
    } catch {
      // A window that cannot store its width opens at the default.
    }
  }
  if (next === sideWidth) return;
  sideWidth = next;
  notify();
}

/**
 * The width the chat gives up to the side dock: its width while the panels are docked on the
 * side and one is open, else 0.
 */
export function useSideDockWidth(): number {
  return useSyncExternalStore(subscribePanels, () => (panelDock() === 'right' && openPanel() ? sidePanelWidth() : 0));
}

/** For tests: back to a window that has chosen nothing. */
export function resetPanelLayout(): void {
  dock = null;
  sideWidth = null;
  lastOpened = 'terminal';
  open = ALL_CLOSED;
  notify();
}

export function togglePanel(id: BottomPanelId): void {
  setPanelOpen(id, !open[id]);
}

/** Close every panel (Escape, or leaving the conversation). */
export function closePanels(): void {
  if (!Object.values(open).some(Boolean)) return;
  open = ALL_CLOSED;
  notify();
}

/**
 * Closing the panels and moving the dock take the pressed button away with them, so the focus goes
 * to the header's button, which shows and hides the panels.
 */
export function focusPanelsButton(): void {
  document.querySelector<HTMLElement>('[data-panels-button]')?.focus();
}

export function usePanelOpen(id: BottomPanelId): boolean {
  return useSyncExternalStore(subscribePanels, () => open[id]);
}

export function clampPanelHeight(value: number): number {
  if (!Number.isFinite(value)) return PANEL_DEFAULT_PX;
  return Math.min(PANEL_MAX_PX, Math.max(PANEL_MIN_PX, Math.round(value)));
}

function storageKey(id: BottomPanelId): string {
  return `aibridge:panel:${id}:${resolvePanelId()}`;
}

/** The height this window last dragged for that panel. */
export function readPanelHeight(id: BottomPanelId): number {
  try {
    const stored = window.localStorage.getItem(storageKey(id));
    if (stored === null) return PANEL_DEFAULT_PX;
    return clampPanelHeight(Number(stored));
  } catch {
    return PANEL_DEFAULT_PX;
  }
}

export function persistPanelHeight(id: BottomPanelId, height: number): void {
  try {
    window.localStorage.setItem(storageKey(id), String(clampPanelHeight(height)));
  } catch {
    // A window that cannot store its height simply opens at the default.
  }
}
