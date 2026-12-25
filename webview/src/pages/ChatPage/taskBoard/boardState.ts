/**
 * Whether the task board is open, how wide it is, and the chats where the user closed it.
 *
 * A tiny external store, like the bottom panels' `panelState`: the button in the top bar, the
 * shortcut, the palette and the board itself are far apart in the tree. Open and width are per
 * window (the window label is the identity, a paired device's connection name on a device), so two
 * windows side by side keep their own. The chats the user closed it in are shared by every window:
 * closing the board in a chat means "not here", wherever that chat is open next.
 */
import { useSyncExternalStore } from 'react';
import { resolvePanelId } from '@/api/bridge/resolvePanelId';

/** The narrowest and widest the board may be dragged. */
export const BOARD_MIN_PX = 280;
export const BOARD_MAX_PX = 640;
export const BOARD_DEFAULT_PX = 360;
/** How many chats remember that the user closed the board in them; the oldest is forgotten first. */
export const CLOSED_CHATS_KEPT = 200;

const CLOSED_KEY = 'aibridge:taskBoard:closedChats';

function openKey(): string {
  return `aibridge:taskBoard:open:${resolvePanelId()}`;
}

function widthKey(): string {
  return `aibridge:taskBoard:width:${resolvePanelId()}`;
}

function read(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function write(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    // A window that cannot store this simply starts closed, at the default width.
  }
}

let open: boolean | null = null;
/** The user opened the board by hand, so it takes focus once it is drawn; work starting does not. */
let focusRequested = false;
/** Root runs this window already opened the board for by itself, so it does so once a run. */
const autoOpened = new Set<string>();
const listeners = new Set<() => void>();

function notify() {
  for (const listener of listeners) listener();
}

function isOpen(): boolean {
  open ??= read(openKey()) === '1';
  return open;
}

export function subscribeBoard(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

function closedChats(): string[] {
  try {
    const parsed: unknown = JSON.parse(read(CLOSED_KEY) ?? '[]');
    return Array.isArray(parsed) ? parsed.filter((id): id is string => typeof id === 'string') : [];
  } catch {
    return [];
  }
}

function setClosedChat(chat: string, closed: boolean): void {
  const rest = closedChats().filter((id) => id !== chat);
  write(CLOSED_KEY, JSON.stringify(closed ? [...rest, chat].slice(-CLOSED_CHATS_KEPT) : rest));
}

/** True when the user closed the board in [chat], so nothing opens it there by itself. */
export function isClosedInChat(chat: string): boolean {
  return closedChats().includes(chat);
}

function apply(value: boolean): void {
  if (isOpen() === value) return;
  open = value;
  write(openKey(), value ? '1' : '0');
  notify();
}

/**
 * The user opens or closes the board. Closing it in a chat stops it opening there by itself;
 * opening it again by hand lets it do so again.
 */
export function setBoardOpen(value: boolean, chat?: string | null): void {
  if (chat) setClosedChat(chat, !value);
  focusRequested = value;
  // A board that is open already hears that it was asked for, and takes the focus.
  if (value && isOpen()) notify();
  else apply(value);
}

/** Whether the board should take focus now; asking answers once. */
export function takeBoardFocusRequest(): boolean {
  const requested = focusRequested;
  focusRequested = false;
  return requested;
}

export function toggleBoard(chat?: string | null): void {
  setBoardOpen(!isOpen(), chat);
}

/**
 * Open the board because work started (the first child of a run, an approved plan), once per run
 * and never in a chat where the user closed it. Returns whether it opened.
 */
export function autoOpenBoard(chat: string, run: string): boolean {
  const key = `${chat}\0${run}`;
  if (autoOpened.has(key)) return false;
  autoOpened.add(key);
  if (isOpen() || isClosedInChat(chat)) return false;
  apply(true);
  return true;
}

export function useBoardOpen(): boolean {
  return useSyncExternalStore(subscribeBoard, isOpen);
}

export function clampBoardWidth(value: number): number {
  if (!Number.isFinite(value)) return BOARD_DEFAULT_PX;
  return Math.min(BOARD_MAX_PX, Math.max(BOARD_MIN_PX, Math.round(value)));
}

/** The width this window last dragged the board to. */
export function readBoardWidth(): number {
  const stored = read(widthKey());
  return stored === null ? BOARD_DEFAULT_PX : clampBoardWidth(Number(stored));
}

export function persistBoardWidth(width: number): void {
  write(widthKey(), String(clampBoardWidth(width)));
}

/** Tests only: forget what this page read and opened by itself. */
export function resetBoardStateForTests(): void {
  open = null;
  focusRequested = false;
  autoOpened.clear();
  notify();
}
