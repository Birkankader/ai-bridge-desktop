import { MessageType } from '@/shared';
import type { Send } from './foosball/link';
import { readRoamers, type Roamer, type RoamPose } from './room/roam';

/** The time between two exchanges, in milliseconds: this figure walks, someone else's does, all stand. */
export const MINE_EVERY = 90;
export const OTHERS_EVERY = 140;
export const STANDING_EVERY = 220;
export const QUIET_EVERY = 700;
/** While the page is not seen: often enough that the server does not take the figure for gone. */
export const HIDDEN_EVERY = 4000;
/** How long to wait after an exchange that failed. */
export const AGAIN = 2000;
const TIMEOUT = 5000;

export interface RoamLinkOptions {
  send: Send;
  /** This page's own mark: of two of one person, the one that began to walk last is theirs. */
  tab: string;
  /** Where the user's figure walks now; null while it sits at its desk. */
  pose: () => RoamPose | null;
  /** How often asking is worth it (`OfficeScene.roamPace`). */
  pace: () => 'mine' | 'others' | 'quiet';
  /** Everyone who walks, the server's clock then, and what this page had said. */
  onRoamers: (roamers: Roamer[], now: number | undefined, said: RoamPose | null) => void;
  /** Another page of the user's walks their figure now. */
  onTaken: () => void;
}

export interface RoamLink {
  /** Asks at once: the user got up or sat down, or the server's last word is that someone walks. */
  wake(): void;
  /** Ends it; a walk of this page's is over for everyone. */
  close(): void;
}

/**
 * The exchange of who walks about with the office server, one question after another as a foosball match
 * has it (foosball/link.ts): where this user's figure is there, where everyone else's is back. While
 * nobody walks it asks nothing and waits to be woken.
 */
export function openRoamLink({ send, tab, pose, pace, onRoamers, onTaken }: RoamLinkOptions): RoamLink {
  let closed = false;
  let asking = false;
  let again = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  // Whether the server has this page's figure walking, and whether anyone does.
  let told = false;
  let someone = true;

  const schedule = (ms: number) => {
    clearTimeout(timer);
    if (!closed) timer = setTimeout(() => void ask(), ms);
  };

  const ask = async () => {
    if (closed || asking) return;
    const said = pose();
    if (!said && !told && !someone) return;
    asking = true;
    again = false;
    const began = Date.now();
    let next: number;
    try {
      const payload = said ? { tab, pose: said, ...(told ? {} : { start: true }) } : told ? { tab, end: true } : { tab };
      const answer = await send<Record<string, unknown>>(MessageType.ROAM_IN_OFFICE, payload, { timeout: TIMEOUT });
      if (closed) return;
      if (typeof answer?.refused === 'string') {
        next = AGAIN;
      } else {
        const taken = answer?.taken === true;
        told = said !== null && !taken;
        const roamers = readRoamers(answer?.roamers);
        someone = roamers.length > 0;
        onRoamers(roamers, typeof answer?.now === 'number' ? answer.now : undefined, said);
        if (taken) onTaken();
        const hurry = pace();
        next = document.hidden ? HIDDEN_EVERY
          : hurry === 'mine' ? MINE_EVERY : hurry === 'others' ? OTHERS_EVERY : pose() ? STANDING_EVERY : QUIET_EVERY;
      }
    } catch {
      // The office is not reached now: the walk goes on here and is told again.
      next = AGAIN;
    } finally {
      asking = false;
    }
    schedule(again ? 0 : Math.max(0, next - (Date.now() - began)));
  };

  void ask();
  return {
    wake() {
      someone = true;
      again = true;
      if (!asking) schedule(0);
    },
    close() {
      if (closed) return;
      closed = true;
      clearTimeout(timer);
      if (told) void send(MessageType.ROAM_IN_OFFICE, { tab, end: true }, { timeout: TIMEOUT }).catch(() => undefined);
    },
  };
}
