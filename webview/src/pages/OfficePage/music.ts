import { useCallback, useEffect, useState } from 'react';
import { untilChange, type Play } from './room/music';

/**
 * How loud the office's music is on this computer, and whether it plays here at all. Kept in
 * localStorage and never sent anywhere: everyone turns it down for themselves.
 */

/** Where the choice is kept, per computer. */
export const MUSIC_KEY = 'aibridge:officeMusic';

export interface MusicSound {
  /** 0 to 100, as YouTube's player takes it. */
  volume: number;
  /** Off: the player is not even loaded, so nothing is asked of YouTube. */
  muted: boolean;
}

/** Low enough to talk over: a song can start while someone works. */
export const DEFAULT_SOUND: MusicSound = { volume: 40, muted: false };

function safeStorage(): Storage | undefined {
  try {
    return typeof window === 'undefined' ? undefined : window.localStorage;
  } catch {
    return undefined;
  }
}

/** The kept choice; nothing, or something that cannot be read, means the default. */
export function readMusicSound(storage: Pick<Storage, 'getItem'> | undefined = safeStorage()): MusicSound {
  try {
    const kept: unknown = JSON.parse(storage?.getItem(MUSIC_KEY) ?? 'null');
    if (!kept || typeof kept !== 'object') return DEFAULT_SOUND;
    const { volume, muted } = kept as Record<string, unknown>;
    return {
      volume: typeof volume === 'number' && Number.isFinite(volume) ? Math.round(Math.min(100, Math.max(0, volume))) : DEFAULT_SOUND.volume,
      muted: muted === true,
    };
  } catch {
    return DEFAULT_SOUND;
  }
}

/** Keeps a choice; a storage that refuses keeps it for this visit only. */
export function writeMusicSound(sound: MusicSound, storage: Pick<Storage, 'setItem'> | undefined = safeStorage()): void {
  try {
    storage?.setItem(MUSIC_KEY, JSON.stringify(sound));
  } catch {
    // Private or full storage: the choice lasts until the page closes.
  }
}

/** This computer's volume and its switch; every window follows a change. */
export function useMusicSound(): [MusicSound, (change: Partial<MusicSound>) => void] {
  const [sound, setSound] = useState<MusicSound>(() => readMusicSound());
  useEffect(() => {
    const changed = (event: StorageEvent) => {
      if (event.key === null || event.key === MUSIC_KEY) setSound(readMusicSound());
    };
    window.addEventListener('storage', changed);
    return () => window.removeEventListener('storage', changed);
  }, []);
  const change = useCallback((next: Partial<MusicSound>) => {
    const kept = { ...readMusicSound(), ...next };
    writeMusicSound(kept);
    setSound(kept);
  }, []);
  return [sound, change];
}

/** The longest wait a timer takes; a longer one is asked for again. */
const LONGEST_WAIT = 60_000;

/** Now on the office server's clock, said again whenever a song is made ready, starts or ends. */
export function useMusicClock(plays: readonly Play[], offset: number): number {
  const [now, setNow] = useState(() => Date.now() + offset);
  useEffect(() => {
    let timer: number | undefined;
    const step = () => {
      const at = Date.now() + offset;
      setNow(at);
      const wait = untilChange(plays, at);
      if (wait !== null) timer = window.setTimeout(step, Math.min(wait, LONGEST_WAIT));
    };
    step();
    return () => window.clearTimeout(timer);
  }, [plays, offset]);
  return now;
}

/**
 * Whether this window is the one that plays the music: with the app open in two windows only one
 * does, and the other takes over when it closes. Where the web view has no locks, every window plays.
 */
export function useMusicTurn(wanted: boolean): boolean {
  const locks = typeof navigator === 'undefined' ? undefined : (navigator as { locks?: LockManager }).locks;
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (!wanted || !locks) return undefined;
    const waiting = new AbortController();
    let release: () => void = () => undefined;
    locks.request(MUSIC_KEY, { signal: waiting.signal }, () => {
      if (waiting.signal.aborted) return undefined;
      setHeld(true);
      return new Promise<void>(resolve => { release = resolve; });
    }).catch(() => undefined);
    return () => {
      waiting.abort();
      release();
      setHeld(false);
    };
  }, [wanted, locks]);
  return locks ? held : wanted;
}
