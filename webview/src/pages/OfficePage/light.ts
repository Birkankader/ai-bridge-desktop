import { useCallback, useEffect, useState } from 'react';

/**
 * Whether the room is drawn by day or at night. It follows the app's theme (light is daytime, dark
 * the evening with desk lamps) until the user turns the room's own sun and moon button: then the room
 * stays as they chose on this computer, kept in localStorage, whatever the theme. Choosing what the
 * theme shows anyway forgets the choice, so the room follows the theme again.
 */

/** Where the choice is kept, per computer: `day`, `night`, or nothing to follow the theme. */
export const LIGHT_KEY = 'aibridge:officeLight';

export type RoomLight = 'day' | 'night';

/** The kept choice; nothing, or a storage that cannot be read, means the theme's. */
export function readRoomLight(storage: Pick<Storage, 'getItem'> | undefined = safeStorage()): RoomLight | null {
  try {
    const value = storage?.getItem(LIGHT_KEY);
    return value === 'day' || value === 'night' ? value : null;
  } catch {
    return null;
  }
}

/** Keeps a choice, or with null forgets it; a storage that refuses keeps it for this visit only. */
export function writeRoomLight(light: RoomLight | null, storage: Pick<Storage, 'setItem' | 'removeItem'> | undefined = safeStorage()): void {
  try {
    if (light) storage?.setItem(LIGHT_KEY, light);
    else storage?.removeItem(LIGHT_KEY);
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

/** Whether the room shows the night: the user's choice, else the theme's. */
export function roomNight(light: RoomLight | null, darkTheme: boolean): boolean {
  return light === null ? darkTheme : light === 'night';
}

/**
 * The choice after the button is pressed: the other of day and night, or nothing when that is what the
 * theme shows anyway.
 */
export function toggledLight(light: RoomLight | null, darkTheme: boolean): RoomLight | null {
  const night = !roomNight(light, darkTheme);
  return night === darkTheme ? null : night ? 'night' : 'day';
}

/** Whether the room is drawn at night on this page, and the button's switch; every window follows a change. */
export function useRoomLight(darkTheme: boolean): { night: boolean; toggle: () => void } {
  const [light, setLight] = useState<RoomLight | null>(() => readRoomLight());
  useEffect(() => {
    const changed = (event: StorageEvent) => {
      if (event.key === null || event.key === LIGHT_KEY) setLight(readRoomLight());
    };
    window.addEventListener('storage', changed);
    return () => window.removeEventListener('storage', changed);
  }, []);
  const toggle = useCallback(() => {
    const next = toggledLight(light, darkTheme);
    writeRoomLight(next);
    setLight(next);
  }, [light, darkTheme]);
  return { night: roomNight(light, darkTheme), toggle };
}
