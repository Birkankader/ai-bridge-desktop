import { useSyncExternalStore } from 'react';
import { closePanels, openPanel, panelDock, subscribePanels } from '../panels/panelState';

/**
 * Whether the summary stands beside the chat. It does by itself in a Git project; the user closes
 * it once and it stays closed, in every window and after a restart. It gives way to the side dock,
 * and comes back when that closes. Where the chat has no room for it, it opens only by hand, over
 * the chat, and that is not remembered.
 *
 * An external store like `panelState`: the button is in the top bar, the summary beside the chat.
 */
export const SUMMARY_WIDTH_PX = 264;
/** The narrowest chat area that keeps a readable column with the summary beside it. */
export const SUMMARY_ROOM_PX = 900;

const CLOSED_KEY = 'aibridge:chatSummary:closed';

export type SummaryPlace = 'beside' | 'over' | null;

interface State {
  /** There is something to show: the chat's folder is in a Git repository. */
  offered: boolean;
  /** The chat area is wide enough to stand beside it. */
  room: boolean;
  /** The task board takes the same place. */
  covered: boolean;
  closed: boolean | null;
  over: boolean;
}

const START: State = { offered: false, room: false, covered: false, closed: null, over: false };
let state: State = START;
const listeners = new Set<() => void>();

function change(next: Partial<State>): void {
  if (Object.entries(next).every(([key, value]) => state[key as keyof State] === value)) return;
  state = { ...state, ...next };
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  const off = subscribePanels(listener);
  return () => {
    listeners.delete(listener);
    off();
  };
}

function isClosed(): boolean {
  if (state.closed === null) {
    try {
      state = { ...state, closed: window.localStorage.getItem(CLOSED_KEY) === '1' };
    } catch {
      state = { ...state, closed: false };
    }
  }
  return state.closed === true;
}

function setClosed(closed: boolean): void {
  try {
    if (closed) window.localStorage.setItem(CLOSED_KEY, '1');
    else window.localStorage.removeItem(CLOSED_KEY);
  } catch {
    // A window that cannot store the choice keeps it until it closes.
  }
  change({ closed });
}

const sideDockOpen = () => panelDock() === 'right' && openPanel() !== null;

/** Where the summary is drawn now, or null while it is not. */
export function summaryPlace(): SummaryPlace {
  if (!state.offered || sideDockOpen() || state.covered) return null;
  if (state.room) return isClosed() ? null : 'beside';
  return state.over ? 'over' : null;
}

export function useSummaryPlace(): SummaryPlace {
  return useSyncExternalStore(subscribe, summaryPlace);
}

/** Whether the chat on screen has a summary to open. */
export function useSummaryOffered(): boolean {
  return useSyncExternalStore(subscribe, () => state.offered);
}

/** The chat page says what it knows: whether there is a summary, and whether it has room. */
export function setSummaryRoom(next: { offered: boolean; room: boolean; covered: boolean }): void {
  // With room again the summary stands beside the chat, or stays closed; it is over nothing.
  change({ ...next, over: next.offered && !next.room && state.over });
}

/** The button in the top bar: show the summary, or put it away. */
export function toggleSummary(): void {
  if (summaryPlace()) {
    closeSummary();
    return;
  }
  // The side dock stands where the summary does.
  if (sideDockOpen()) closePanels();
  if (state.room) setClosed(false);
  else change({ over: true });
}

export function closeSummary(): void {
  if (state.room) setClosed(true);
  else change({ over: false });
}

/** For tests: a window where nothing was chosen. */
export function resetSummary(): void {
  state = START;
  for (const listener of listeners) listener();
}
