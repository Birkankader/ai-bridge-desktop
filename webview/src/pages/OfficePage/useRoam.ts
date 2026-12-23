import { useCallback, useEffect, useMemo, useRef, useState, type RefObject } from 'react';
import toast from 'react-hot-toast';
import { useBridge } from '@/hooks/useBridge';
import { useTranslation } from '@/i18n';
import { isTypingTarget } from '@/utils/typingTarget';
import type { OfficeView } from './officeTypes';
import { openRoamLink, type RoamLink } from './roamLink';
import type { RoomPlace } from './room/lounge';
import type { OfficeScene, RoamListener } from './room/OfficeScene';
import { readRoam } from './room/roam';
import { isWalkKey, type RoamState } from './room/Roaming';
import { EMOTES, type Emote } from './room/uses';
import type { ShopOutcome } from './useOffice';

/** The user's walk about the office: what it shows, and what the page can ask of it. */
export interface Roam {
  /** What is in reach, in hand and being done; null while the figure sits at its desk. */
  state: RoamState | null;
  /** Whether the office server passes the walk on; an older one leaves it to be seen here only. */
  shared: boolean;
  /** Whether everyone may carry the office's things, not only who bought them. */
  carryAll: boolean;
  /** Gets up, and with a target goes there and uses it, or with `carry` takes it up. False when it cannot. */
  start: (target?: string, carry?: boolean) => boolean;
  stop: () => void;
  use: () => void;
  /** Takes up what is in reach, or puts down what is carried. */
  carry: () => void;
  turn: (direction: 1 | -1) => void;
  /** Starts rolling a snowball, or puts down the one it pushes. */
  ball: () => void;
  emote: (kind: Emote) => void;
  back: () => void;
}

interface Options {
  scene: RefObject<OfficeScene | null>;
  view: OfficeView | null;
  /** The user's own person id, if they are in the room. */
  me: string | null;
  connected: boolean;
  /** The room is drawn still: nobody walks. */
  still: boolean;
  place: (id: number, place: RoomPlace) => Promise<ShopOutcome>;
  toggle: (id: number, on: boolean) => Promise<ShopOutcome>;
}

/** How long a thing just put down or switched stays as the user left it after the answer, until the room was told of it. */
const SETTLE = 120;
const NOTHING_NEAR: RoamState = { near: null, doing: null, carrying: null, ball: null, snow: false, running: false };

/** Whether something of the page's own has the keys: an open dialog, a menu or a list. */
function keysTaken(event: KeyboardEvent): boolean {
  if (event.defaultPrevented || event.ctrlKey || event.altKey || event.metaKey || isTypingTarget(event)) return true;
  if (document.querySelector('[role="dialog"], [role="menu"], [role="listbox"]')) return true;
  // The arrows move along a row of tabs.
  return event.code.startsWith('Arrow') && event.target instanceof Element && event.target.closest('[role="tablist"]') !== null;
}

/**
 * Walking about the office: the keys and the page's buttons move the user's figure (OfficeScene), and
 * the office server passes on where everyone's is (roamLink.ts). Nothing of it is kept.
 */
export function useRoam({ scene, view, me, connected, still, place, toggle }: Options): Roam {
  const { t } = useTranslation('office');
  const { send } = useBridge();
  const [state, setState] = useState<RoamState | null>(null);
  const link = useRef<RoamLink | null>(null);
  const roam = connected ? readRoam(view?.roam) : null;
  const shared = roam !== null;
  const carryAll = roam?.carry === true;
  const someone = (roam?.roamers.length ?? 0) > 0;
  const walking = state !== null;
  const meRef = useRef(me);
  useEffect(() => {
    meRef.current = me;
  }, [me]);

  useEffect(() => {
    scene.current?.setCarryAll(carryAll);
  }, [scene, carryAll]);

  // One link while the server can pass walks on and the room moves.
  useEffect(() => {
    if (!shared || still) return undefined;
    const drawn = scene.current;
    const opened = openRoamLink({
      send,
      tab: crypto.randomUUID(),
      pose: () => scene.current?.roamPose() ?? null,
      pace: () => scene.current?.roamPace() ?? 'quiet',
      onRoamers: (roamers, now, said) => {
        const mine = roamers.find(roamer => roamer.id === meRef.current);
        // The server knows it in someone else's hands, or gone: it is let go of here.
        if (said?.carry !== undefined && mine && mine.carry === undefined && scene.current?.roamPose()?.carry === said.carry) {
          scene.current?.walk.letGo();
          toast(t('walk.refused.carried'));
        }
        scene.current?.setRoamers(roamers, now);
      },
      onTaken: () => {
        scene.current?.stopRoaming();
        toast(t('walk.elsewhere'));
      },
    });
    link.current = opened;
    return () => {
      link.current = null;
      opened.close();
      drawn?.setRoamers([]);
    };
  }, [shared, still, send, scene, t]);

  // Someone got up, as the presence says, or the user did or sat down again.
  useEffect(() => {
    if (someone) link.current?.wake();
  }, [someone]);
  useEffect(() => {
    link.current?.wake();
  }, [walking]);

  const asked = useCallback(async (question: Promise<ShopOutcome>) => {
    try {
      const { refused } = await question;
      if (refused) {
        toast.error(t(`walk.refused.${refused}`, { defaultValue: t(`shop.refused.${refused}`, { defaultValue: t('shop.refused.other') }) }));
      }
    } catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
    await new Promise(resolve => setTimeout(resolve, SETTLE));
  }, [t]);

  const listener = useMemo<RoamListener>(() => ({
    change: setState,
    end: () => setState(null),
    refuse: why => toast(t(`walk.${why}`), { id: 'office-walk' }),
    put: (id, to) => asked(place(id, to)),
    toggle: (id, on) => asked(toggle(id, on)),
  }), [asked, place, toggle, t]);

  const start = useCallback((target?: string, carry?: boolean) => {
    const drawn = scene.current;
    if (!drawn?.startRoaming(listener, target, carry)) return false;
    setState(current => current ?? NOTHING_NEAR);
    return true;
  }, [scene, listener]);
  const stop = useCallback(() => scene.current?.stopRoaming(), [scene]);
  const use = useCallback(() => scene.current?.walk.use(), [scene]);
  const carry = useCallback(() => {
    const walk = scene.current?.walk;
    if (!walk) return;
    if (scene.current?.roamPose()?.carry === undefined) walk.pickUp();
    else walk.putDown();
  }, [scene]);
  const turn = useCallback((direction: 1 | -1) => scene.current?.walk.turnCarried(direction), [scene]);
  const ball = useCallback(() => scene.current?.walk.ball(), [scene]);
  const emote = useCallback((kind: Emote) => scene.current?.walk.emote(kind), [scene]);
  const back = useCallback(() => scene.current?.walk.back(), [scene]);

  // The room no longer draws walks, or is gone: the walk is over with it.
  useEffect(() => {
    if (still) setState(null);
  }, [still]);

  useEffect(() => {
    if (!walking) return undefined;
    const walk = () => scene.current?.walk;
    const down = (event: KeyboardEvent) => {
      if (keysTaken(event)) return;
      const { code } = event;
      if (isWalkKey(code)) {
        walk()?.key(code, true);
      } else if (code === 'ShiftLeft' || code === 'ShiftRight') {
        walk()?.run(true);
        return;
      } else if (event.repeat) {
        return;
      } else if (code === 'KeyE') {
        walk()?.use();
      } else if (code === 'KeyG') {
        carry();
      } else if (code === 'KeyF') {
        walk()?.ball();
      } else if (code === 'KeyQ' || code === 'KeyR') {
        walk()?.turnCarried(code === 'KeyQ' ? 1 : -1);
      } else if (code === 'Escape') {
        walk()?.back();
      } else {
        const index = /^Digit([1-9])$/.exec(code)?.[1];
        const kind = index ? EMOTES[Number(index) - 1] : undefined;
        if (!kind) return;
        walk()?.emote(kind);
      }
      event.preventDefault();
    };
    const up = (event: KeyboardEvent) => {
      if (isWalkKey(event.code)) walk()?.key(event.code, false);
      else if (event.code === 'ShiftLeft' || event.code === 'ShiftRight') walk()?.run(false);
    };
    // A key let go of where this page does not hear it would walk on by itself.
    const release = () => walk()?.release();
    const focused = (event: FocusEvent) => {
      if (isTypingTarget(event)) release();
    };
    window.addEventListener('keydown', down);
    window.addEventListener('keyup', up);
    window.addEventListener('blur', release);
    document.addEventListener('focusin', focused);
    return () => {
      window.removeEventListener('keydown', down);
      window.removeEventListener('keyup', up);
      window.removeEventListener('blur', release);
      document.removeEventListener('focusin', focused);
    };
  }, [walking, scene, carry]);

  return { state, shared, carryAll, start, stop, use, carry, turn, ball, emote, back };
}
