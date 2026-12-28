/**
 * The shells of this window's terminal panel, and the commands it ran.
 *
 * They live here and not in the panel, because the panel goes away with the chat page: a settings
 * page or the Board in between must not cost the user a running dev server, and a test started in
 * one project goes on while a chat of another is on screen. Each shell belongs to the folder it was
 * opened in and is drawn only there. It ends when its tab is closed or the window goes.
 */
import { useEffect, useSyncExternalStore } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, isSameWorkingDir } from '@/shared';
import { setPanelOpen } from './panelState';

type Send = ReturnType<typeof useBridgeContext>['send'];

/** A command line the user chose, and the name it goes by. */
export interface CommandRun {
  name: string;
  command: string;
  /** It runs the project's tests: it passes or fails, where another command only ends. */
  test?: boolean;
}

export interface TerminalTab {
  id: string;
  /** The folder's name, or the command's. Empty: the panel's own word. */
  title: string;
  workingDir: string;
  /** Set when the tab runs one command and ends with it. */
  run?: CommandRun;
  /** The exit code, once the shell has ended. */
  exitCode?: number;
  /** When it ended, in milliseconds. */
  endedAt?: number;
  /** The user has looked at how it ended. */
  noticed?: boolean;
}

export interface TerminalState {
  tabs: readonly TerminalTab[];
  /** The tab in front of each folder. */
  active: Readonly<Record<string, string>>;
  /** Why the last shell of a folder did not open. */
  errors: Readonly<Record<string, string>>;
}

interface OpenAnswer {
  status?: string;
  error?: string;
  terminal?: { id?: string; title?: string };
}

interface OutputPayload {
  terminalId?: string;
  data?: string;
  exitCode?: number | null;
}

/** The most output kept per terminal, for a view that is drawn again or not drawn yet. */
export const MAX_LOG = 256 * 1024;
/** How much of that is kept from the beginning (the cursor query and the prompt). */
const LOG_HEAD = 64 * 1024;

const EMPTY: TerminalState = { tabs: [], active: {}, errors: {} };

/** Writes into the emulator of a tab. [replay]: it was shown before, so its queries are not answered again. */
export type TerminalWriter = (data: string, replay: boolean) => void;

let state = EMPTY;
const listeners = new Set<() => void>();
const writers = new Map<string, TerminalWriter>();
/** What each terminal printed: `shown` went to an emulator, `waiting` has not yet. */
const logs = new Map<string, { shown: string; waiting: string }>();
/** Exits that came before the answer that names the tab. */
const early = new Map<string, number>();
/** The folders a shell is being opened in, by `key` and what it runs. */
const opening = new Set<string>();

const key = (workingDir: string) => workingDir.replace(/\\/g, '/').replace(/\/+$/, '').toLowerCase();

function set(change: Partial<TerminalState>): void {
  state = { ...state, ...change };
  for (const listener of listeners) listener();
}

export function terminalState(): TerminalState {
  return state;
}

export function useTerminals(): TerminalState {
  return useSyncExternalStore((listener) => {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  }, terminalState);
}

export function terminalsOf(current: TerminalState, workingDir: string | null): readonly TerminalTab[] {
  return workingDir === null ? [] : current.tabs.filter((tab) => isSameWorkingDir(tab.workingDir, workingDir));
}

/** The tab in front of a folder's terminals. */
export function activeTerminalOf(current: TerminalState, workingDir: string | null): string | null {
  const own = terminalsOf(current, workingDir);
  const chosen = workingDir === null ? undefined : current.active[key(workingDir)];
  return own.find((tab) => tab.id === chosen)?.id ?? own[0]?.id ?? null;
}

export function selectTerminal(workingDir: string, id: string): void {
  set({ active: { ...state.active, [key(workingDir)]: id } });
}

/** Past the cap, the beginning and the newest output stay; only the middle is dropped. */
function capped(text: string): string {
  return text.length <= MAX_LOG ? text : text.slice(0, LOG_HEAD) + text.slice(text.length - (MAX_LOG - LOG_HEAD));
}

export function takeTerminalOutput({ terminalId: id, data, exitCode }: OutputPayload): void {
  if (!id) return;
  if (data) {
    const log = logs.get(id) ?? { shown: '', waiting: '' };
    const write = writers.get(id);
    if (write) {
      log.shown = capped(log.shown + data);
      write(data, false);
    } else {
      log.waiting = capped(log.waiting + data);
    }
    logs.set(id, log);
  }
  if (exitCode === undefined || exitCode === null) return;
  if (state.tabs.some((tab) => tab.id === id)) {
    set({ tabs: state.tabs.map((tab) => (tab.id === id ? { ...tab, exitCode, endedAt: Date.now() } : tab)) });
  } else {
    early.set(id, exitCode);
  }
}

/** The emulator of a tab is there (it gets what it missed), or gone. */
export function registerTerminal(id: string, write: TerminalWriter | null): void {
  if (!write) {
    writers.delete(id);
    return;
  }
  writers.set(id, write);
  const log = logs.get(id);
  if (!log) return;
  if (log.shown) write(log.shown, true);
  if (log.waiting) write(log.waiting, false);
  logs.set(id, { shown: capped(log.shown + log.waiting), waiting: '' });
}

/** Whether a shell of this folder is on its way, so the panel does not open another. */
export function isOpening(workingDir: string): boolean {
  return [...opening].some((entry) => entry.startsWith(`${key(workingDir)}\n`));
}

/** Open a shell in [workingDir]; with [run] it runs that command and ends with it. */
export async function openTerminal(send: Send, workingDir: string, failed: string, run?: CommandRun): Promise<void> {
  const entry = `${key(workingDir)}\n${run?.command ?? ''}`;
  if (opening.has(entry)) return;
  opening.add(entry);
  const { [key(workingDir)]: _cleared, ...errors } = state.errors;
  set({ errors });
  try {
    const answer = await send<OpenAnswer>(MessageType.TERMINAL_OPEN, {
      workingDir, cols: 80, rows: 24, ...(run ? { command: run.command } : {}),
    });
    const id = answer?.terminal?.id;
    if (answer?.status !== 'ok' || !id) throw new Error(answer?.error || failed);
    const tab: TerminalTab = { id, title: run?.name ?? answer.terminal?.title ?? '', workingDir, run };
    const exitCode = early.get(id);
    early.delete(id);
    set({
      tabs: [...state.tabs, exitCode === undefined ? tab : { ...tab, exitCode, endedAt: Date.now() }],
      active: { ...state.active, [key(workingDir)]: id },
    });
  } catch (error) {
    set({ errors: { ...state.errors, [key(workingDir)]: error instanceof Error && error.message ? error.message : failed } });
  } finally {
    opening.delete(entry);
  }
}

/** End the shell and forget its tab. */
export function closeTerminal(send: Send, id: string): void {
  void send(MessageType.TERMINAL_CLOSE, { terminalId: id }).catch(() => undefined);
  writers.delete(id);
  logs.delete(id);
  set({ tabs: state.tabs.filter((tab) => tab.id !== id) });
}

export function terminalErrorOf(current: TerminalState, workingDir: string | null): string | null {
  return workingDir === null ? null : current.errors[key(workingDir)] ?? null;
}

/** The newest tab that runs [command] in this folder. */
export function runOf(current: TerminalState, workingDir: string | null, command: string): TerminalTab | undefined {
  return terminalsOf(current, workingDir).filter((tab) => tab.run?.command === command).pop();
}

/**
 * Run a command the user clicked, with its output in the terminal panel. One that still runs is
 * brought to the front instead of started a second time; the tab of an earlier run is replaced.
 */
export async function runCommand(send: Send, workingDir: string, run: CommandRun, failed: string): Promise<void> {
  const earlier = runOf(state, workingDir, run.command);
  if (earlier && earlier.exitCode === undefined) {
    selectTerminal(workingDir, earlier.id);
    setPanelOpen('terminal', true);
    return;
  }
  const opened = openTerminal(send, workingDir, failed, run);
  // The panel opens with the command on its way, so it starts no shell of its own.
  setPanelOpen('terminal', true);
  await opened;
  if (earlier && runOf(state, workingDir, run.command)?.id !== earlier.id) closeTerminal(send, earlier.id);
}

/** The user opened the commands: how the ended ones ended is known. */
export function noticeRuns(workingDir: string): void {
  const ended = new Set(terminalsOf(state, workingDir).filter((tab) => tab.run && tab.exitCode !== undefined && !tab.noticed));
  if (ended.size > 0) set({ tabs: state.tabs.map((tab) => (ended.has(tab) ? { ...tab, noticed: true } : tab)) });
}

/** Listens for the output of every terminal while the page lives, whatever it shows. */
export function useTerminalOutput(): void {
  const { subscribe } = useBridgeContext();
  useEffect(() => subscribe(MessageType.TERMINAL_OUTPUT, (message) => {
    takeTerminalOutput((message.payload ?? {}) as OutputPayload);
  }), [subscribe]);
}

/** For tests: a window with no terminals. */
export function resetTerminals(): void {
  state = EMPTY;
  writers.clear();
  logs.clear();
  early.clear();
  opening.clear();
  for (const listener of listeners) listener();
}
