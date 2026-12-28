import type { RunningSession } from './useRunningSessions';

/** Asks the rail to open the next chat that waits for the user; the header's button sends it. */
export const NEXT_WAITING_EVENT = 'aibridge:next-waiting-chat';

/** The chats that wait for the user, the one whose work began first at the start. */
export function waitingChats(running: ReadonlyMap<string, RunningSession>): string[] {
  return [...running]
    .filter(([, session]) => session.status === 'waiting')
    .sort(([, a], [, b]) => a.createdAt - b.createdAt)
    .map(([id]) => id);
}

/** The one after the chat on screen, so pressing again goes round them all; null when there is no other. */
export function nextWaiting(running: ReadonlyMap<string, RunningSession>, onScreen: string | null): string | null {
  const ids = waitingChats(running);
  const next = ids[(onScreen === null ? 0 : ids.indexOf(onScreen) + 1) % ids.length];
  return next === undefined || next === onScreen ? null : next;
}
