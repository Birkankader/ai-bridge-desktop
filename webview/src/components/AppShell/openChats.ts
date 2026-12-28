/**
 * The chats this window has open as tabs.
 *
 * A tiny external store rather than a React context, like `panelState`: the header that draws the
 * tabs goes away behind a settings page, and the tabs have to be the same when it comes back. The
 * list belongs to the window and is kept in this web view's storage under the window's label, so it
 * is there again after a restart.
 *
 * Only the first window keeps its label across a restart; the others come back under a fresh one,
 * on the page they showed. Such a window takes over the tabs of the window that is gone and showed
 * the same chat ({@link adoptOpenChats}). Whether a window is gone is told by the lock every window
 * holds while its page lives.
 */
import { useSyncExternalStore } from 'react';
import { resolvePanelId } from '@/api/bridge/resolvePanelId';

export interface OpenChat {
  id: string;
  /** Empty until the chat has one. */
  title: string;
  workingDir: string;
  workspace?: string;
  /** The page of the chat, with its place in the query. */
  href: string;
  /** When its last turn ended while another chat was on screen, in milliseconds. */
  finishedAt?: number;
  /** When it was last on screen, in milliseconds. */
  seenAt: number;
}

interface Stored {
  tabs: OpenChat[];
  /** The chat that was on screen last. */
  current: string | null;
  savedAt: number;
}

/** Past this many the tab that was on screen longest ago makes room. */
export const MAX_OPEN_CHATS = 20;
/** The tabs of a window that never came back are forgotten after this long. */
const FORGET_AFTER_MS = 30 * 24 * 60 * 60 * 1000;

const PREFIX = 'aibridge:openChats:';
const storageKey = () => PREFIX + resolvePanelId();

function isOpenChat(value: unknown): value is OpenChat {
  const chat = value as OpenChat | null;
  return !!chat && typeof chat.id === 'string' && chat.id !== '' && typeof chat.title === 'string'
    && typeof chat.workingDir === 'string' && typeof chat.href === 'string' && chat.href.startsWith('/sessions/')
    && typeof chat.seenAt === 'number';
}

function parse(raw: string | null): Stored | null {
  try {
    const value = JSON.parse(raw ?? 'null') as Partial<Stored> | null;
    if (!value || !Array.isArray(value.tabs)) return null;
    return {
      tabs: value.tabs.filter(isOpenChat).slice(0, MAX_OPEN_CHATS),
      current: typeof value.current === 'string' ? value.current : null,
      savedAt: typeof value.savedAt === 'number' ? value.savedAt : 0,
    };
  } catch {
    return null;
  }
}

function read(key: string): Stored | null {
  try {
    return parse(window.localStorage.getItem(key));
  } catch {
    return null;
  }
}

let tabs: readonly OpenChat[] | null = null;
let current: string | null = null;
/** The chats that were at work when last looked at, for the ones that end. */
let working: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

export function openChats(): readonly OpenChat[] {
  if (tabs === null) {
    const stored = read(storageKey());
    tabs = stored?.tabs ?? [];
    current = stored?.current ?? null;
  }
  return tabs;
}

function write(next: readonly OpenChat[]): void {
  tabs = next;
  try {
    window.localStorage.setItem(storageKey(), JSON.stringify({ tabs: next, current, savedAt: Date.now() }));
  } catch {
    // A window that cannot store its tabs keeps them until it closes.
  }
  for (const listener of listeners) listener();
}

export function useOpenChats(): readonly OpenChat[] {
  return useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  }, openChats);
}

/** The chat [chat] is on screen: its tab is there, last in the row when it is new. */
export function showChat(chat: Omit<OpenChat, 'seenAt' | 'finishedAt'>): void {
  const before = openChats();
  const known = before.find((tab) => tab.id === chat.id);
  const same = known && current === chat.id && (!chat.title || known.title === chat.title)
    && known.href === chat.href && known.workingDir === chat.workingDir && known.workspace === chat.workspace;
  if (same) return;
  current = chat.id;
  const shown: OpenChat = { ...known, ...chat, title: chat.title || known?.title || '', seenAt: Date.now() };
  let next = known ? before.map((tab) => (tab.id === chat.id ? shown : tab)) : [...before, shown];
  if (next.length > MAX_OPEN_CHATS) {
    const oldest = next.reduce((a, b) => (b.id !== chat.id && b.seenAt < a.seenAt ? b : a), next[0]);
    next = next.filter((tab) => tab !== oldest);
  }
  write(next);
}

/** Take the tabs of these chats away. The chats themselves stay where they are. */
export function closeChats(ids: readonly string[]): void {
  const before = openChats();
  const next = before.filter((tab) => !ids.includes(tab.id));
  if (next.length !== before.length) write(next);
}

/** Put the tab [id] where the tab [target] stands; the ones between make room. */
export function moveChat(id: string, target: string): void {
  const before = openChats();
  const from = before.findIndex((tab) => tab.id === id);
  const to = before.findIndex((tab) => tab.id === target);
  if (from < 0 || to < 0 || from === to) return;
  const next = before.filter((tab) => tab.id !== id);
  next.splice(to, 0, before[from]);
  write(next);
}

/** The titles the lists know now. */
export function retitleChats(titleOf: (id: string) => string | undefined): void {
  const before = openChats();
  let changed = false;
  const next = before.map((tab) => {
    const title = titleOf(tab.id);
    if (!title || title === tab.title) return tab;
    changed = true;
    return { ...tab, title };
  });
  if (changed) write(next);
}

/**
 * Which chats are at work now. One that was and no longer is has something new to read, unless it
 * is the chat on screen.
 */
export function noteWorking(now: ReadonlySet<string>, onScreen: string | null): void {
  const ended = new Set([...working].filter((id) => !now.has(id) && id !== onScreen));
  working = new Set(now);
  if (ended.size === 0 || !openChats().some((tab) => ended.has(tab.id))) return;
  const at = Date.now();
  write(openChats().map((tab) => (ended.has(tab.id) ? { ...tab, finishedAt: at } : tab)));
}

const lockName = (panelId: string) => `aibridge:window:${panelId}`;
let adoption: Promise<void> | null = null;

/**
 * Once per page: hold this window's lock, and take over the tabs of a window that is gone when this
 * one came back in its place, on [onScreen]. Without the locks (a paired device over plain HTTP,
 * whose label does not change) nothing is taken over.
 */
export function adoptOpenChats(onScreen: string | null): Promise<void> {
  adoption ??= adopt(onScreen).catch((error: unknown) => {
    console.warn('[openChats] the tabs of a closed window were not looked for', error);
  });
  return adoption;
}

async function adopt(onScreen: string | null): Promise<void> {
  const locks = typeof navigator === 'undefined' ? undefined : navigator.locks;
  if (!locks) return;
  // Before the first showChat of this page can have changed it.
  const own = read(storageKey());
  void locks.request(lockName(resolvePanelId()), () => new Promise<void>(() => {}));
  if (own?.current === onScreen && onScreen !== null) return;
  const { held = [], pending = [] } = await locks.query();
  const alive = new Set([...held, ...pending].map((lock) => lock.name));
  const gone: { key: string; stored: Stored }[] = [];
  for (let index = 0; index < window.localStorage.length; index += 1) {
    const key = window.localStorage.key(index);
    if (!key?.startsWith(PREFIX) || key === storageKey() || alive.has(lockName(key.slice(PREFIX.length)))) continue;
    gone.push({ key, stored: read(key) ?? { tabs: [], current: null, savedAt: 0 } });
  }
  const mine = gone
    .filter(({ stored }) => onScreen !== null && stored.current === onScreen)
    .sort((a, b) => b.stored.savedAt - a.stored.savedAt)[0];
  if (mine) {
    // The chat on screen has its tab already; the others stand where they stood.
    const shown = openChats().find((tab) => tab.id === onScreen);
    write(mine.stored.tabs.map((tab) => (tab.id === onScreen && shown ? shown : tab)));
  }
  for (const { key, stored } of gone) {
    if (key === mine?.key || Date.now() - stored.savedAt > FORGET_AFTER_MS) window.localStorage.removeItem(key);
  }
}

/** For tests: a window that has just opened. */
export function resetOpenChats(): void {
  tabs = null;
  current = null;
  working = new Set();
  adoption = null;
}
