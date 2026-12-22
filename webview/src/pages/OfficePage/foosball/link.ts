import { MessageType } from '@/shared';
import { readMatch, type FoosballMatch } from './foosball';

/** Asks the core; `useBridge`'s own `send`. */
export type Send = <T = unknown>(type: string, payload?: Record<string, unknown>, options?: { timeout?: number }) => Promise<T>;

/** The time between two exchanges of someone who plays, and of someone who watches, in milliseconds. */
export const PLAY_EVERY = 33;
export const WATCH_EVERY = 100;
/** How long to wait after an exchange that failed. */
const AGAIN = 500;
const TIMEOUT = 5000;

export interface LinkOptions {
  send: Send;
  match: number;
  every: number;
  /** What this side says now: its frame, and from the one who runs the game the score. Nothing when it watches. */
  say?: () => Record<string, unknown>;
  /** A newer frame of the other side. */
  onFrame: (frame: number[]) => void;
  onMatch: (match: FoosballMatch) => void;
  /** The server knows no such match any more. */
  onGone: () => void;
}

/**
 * The exchange of one match with the office server, one question after another: this side's newest
 * numbers there, the other side's back. One is under way at a time, so a slow network gets fewer of them
 * and never a queue. It goes on until the match is over or gone, or the returned function is called.
 */
export function openLink({ send, match, every, say, onFrame, onMatch, onGone }: LinkOptions): () => void {
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let after = 0;
  const ask = async () => {
    const began = Date.now();
    let next = every;
    try {
      const answer = await send<Record<string, unknown>>(
        MessageType.EXCHANGE_OFFICE_FOOSBALL_FRAME,
        { match, after, ...say?.() },
        { timeout: TIMEOUT },
      );
      if (stopped) return;
      if (answer?.refused === 'unknownMatch') {
        stopped = true;
        onGone();
        return;
      }
      if (typeof answer?.refused === 'string') {
        next = AGAIN;
      } else {
        if (typeof answer?.seq === 'number') after = answer.seq;
        if (Array.isArray(answer?.frame)) onFrame(answer.frame as number[]);
        const now = readMatch(answer?.match);
        if (now) onMatch(now);
        if (now?.stage === 'over') stopped = true;
      }
    } catch {
      // The office is not reached now: the game waits and this asks again.
      next = AGAIN;
    }
    if (!stopped) timer = setTimeout(() => void ask(), Math.max(0, next - (Date.now() - began)));
  };
  void ask();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}
