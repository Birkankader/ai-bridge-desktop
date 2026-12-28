import { useCallback, useEffect, useState } from 'react';

/**
 * Whether the room moves. It stands still when the system asks for reduced motion (on Windows:
 * Settings › Accessibility › Visual effects › Animation effects off, or "Adjust for best
 * performance", common on remote and virtual desktops) or when the app's low-resource mode is on.
 * The room then says why, and **Play anyway** animates it on this computer, kept in localStorage.
 */

/** Where Play anyway is kept, per computer: `play`, or nothing. */
export const MOTION_KEY = 'aibridge:officeMotion';
const PLAY = 'play';

/** Why the room would stand still: low-resource mode, or the system's reduced motion (on Windows its animation effects). */
export type StillReason = 'lowResource' | 'windowsAnimations' | 'reducedMotion';

export interface RoomMotion {
  /** Draw still frames only. */
  still: boolean;
  /** Why the room would stand still, or null when nothing asks it to. */
  reason: StillReason | null;
  /** The user chose Play anyway on this computer. */
  playAnyway: boolean;
}

export function roomMotion(input: { reduced: boolean; lowResource: boolean; playAnyway: boolean; windows: boolean }): RoomMotion {
  const reason: StillReason | null = input.lowResource
    ? 'lowResource'
    : input.reduced
      ? input.windows ? 'windowsAnimations' : 'reducedMotion'
      : null;
  return { still: reason !== null && !input.playAnyway, reason, playAnyway: input.playAnyway };
}

/** Whether Play anyway is on; a storage that cannot be read means no. */
export function readPlayAnyway(storage: Pick<Storage, 'getItem'> | undefined = safeStorage(), key = MOTION_KEY): boolean {
  try {
    return storage?.getItem(key) === PLAY;
  } catch {
    return false;
  }
}

/** Keeps Play anyway on or takes it away; a storage that refuses keeps it for this visit only. */
export function writePlayAnyway(play: boolean, storage: Pick<Storage, 'setItem' | 'removeItem'> | undefined = safeStorage(), key = MOTION_KEY): void {
  try {
    if (play) storage?.setItem(key, PLAY);
    else storage?.removeItem(key);
  } catch {
    // Private or full storage: the choice lasts until the page closes.
  }
}

function safeStorage(): Storage | undefined {
  try {
    return typeof window === 'undefined' ? undefined : window.localStorage;
  } catch {
    return undefined;
  }
}

/** Whether this computer runs Windows, whose own setting is then named. */
export function isWindowsClient(userAgent = typeof navigator === 'undefined' ? '' : navigator.userAgent): boolean {
  return /windows/i.test(userAgent);
}

export function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() =>
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      && window.matchMedia('(prefers-reduced-motion: reduce)').matches);
  useEffect(() => {
    if (typeof window.matchMedia !== 'function') return undefined;
    const query = window.matchMedia('(prefers-reduced-motion: reduce)');
    const change = () => setReduced(query.matches);
    query.addEventListener('change', change);
    return () => query.removeEventListener('change', change);
  }, []);
  return reduced;
}

/** The room's motion for this page, and the switch of Play anyway; every window follows a change. */
export function useRoomMotion(lowResource: boolean): RoomMotion & { setPlayAnyway: (play: boolean) => void } {
  const reduced = usePrefersReducedMotion();
  const [playAnyway, setPlay] = useState(() => readPlayAnyway());
  useEffect(() => {
    const changed = (event: StorageEvent) => {
      if (event.key === null || event.key === MOTION_KEY) setPlay(readPlayAnyway());
    };
    window.addEventListener('storage', changed);
    return () => window.removeEventListener('storage', changed);
  }, []);
  const setPlayAnyway = useCallback((play: boolean) => {
    writePlayAnyway(play);
    setPlay(play);
  }, []);
  return { ...roomMotion({ reduced, lowResource, playAnyway, windows: isWindowsClient() }), setPlayAnyway };
}
