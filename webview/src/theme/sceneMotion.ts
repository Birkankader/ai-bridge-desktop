import { useSyncExternalStore } from 'react';
import {
  isWindowsClient, readPlayAnyway, roomMotion, usePrefersReducedMotion, writePlayAnyway, type RoomMotion,
} from '@/pages/OfficePage/motion';

/** Where Play anyway of the live scenes is kept, per computer, as the office keeps its own. */
export const SCENE_MOTION_KEY = 'aibridge:sceneMotion';

const followers = new Set<() => void>();
let playAnyway = readPlayAnyway(undefined, SCENE_MOTION_KEY);

function refresh(): void {
  playAnyway = readPlayAnyway(undefined, SCENE_MOTION_KEY);
  followers.forEach((follow) => follow());
}
function onStorage(event: StorageEvent): void {
  if (event.key === null || event.key === SCENE_MOTION_KEY) refresh();
}
function subscribe(follow: () => void): () => void {
  if (followers.size === 0) window.addEventListener('storage', onStorage);
  followers.add(follow);
  return () => {
    followers.delete(follow);
    if (followers.size === 0) window.removeEventListener('storage', onStorage);
  };
}

/** Lets the scene move although the system asks for less motion or low-resource mode is on, or takes that back. */
export function setScenePlayAnyway(play: boolean): void {
  writePlayAnyway(play, undefined, SCENE_MOTION_KEY);
  playAnyway = play;
  followers.forEach((follow) => follow());
}

/** Whether something asks the scene to stand still, what it is, and whether the user plays it anyway. */
export function useSceneMotion(lowResource: boolean): RoomMotion {
  const reduced = usePrefersReducedMotion();
  const anyway = useSyncExternalStore(subscribe, () => playAnyway);
  return roomMotion({ reduced, lowResource, playAnyway: anyway, windows: isWindowsClient() });
}
