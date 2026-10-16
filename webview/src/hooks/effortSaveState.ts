import { useCallback, useSyncExternalStore } from 'react';

type SaveState = { isSaving: boolean; error: string | null };
const IDLE: SaveState = { isSaving: false, error: null };
const states = new Map<string, SaveState>();
const listeners = new Map<string, Set<() => void>>();
const emit = (key: string) => listeners.get(key)?.forEach((listener) => listener());

/** One in-flight choice per project across all mounted effort controls. */
export function beginEffortSave(key: string): boolean {
  if (states.get(key)?.isSaving) return false;
  states.set(key, { isSaving: true, error: null });
  emit(key);
  return true;
}
export function finishEffortSave(key: string, error: string | null) {
  if (listeners.has(key)) states.set(key, { isSaving: false, error });
  else states.delete(key);
  emit(key);
}
export function useEffortSaveState(key: string): SaveState {
  const subscribe = useCallback((listener: () => void) => {
    let group = listeners.get(key);
    if (!group) { group = new Set(); listeners.set(key, group); }
    group.add(listener);
    return () => {
      group.delete(listener);
      if (!group.size) {
        listeners.delete(key);
        if (!states.get(key)?.isSaving) states.delete(key);
      }
    };
  }, [key]);
  const snapshot = useCallback(() => states.get(key) ?? IDLE, [key]);
  return useSyncExternalStore(subscribe, snapshot, snapshot);
}
