import { useRef } from 'react';

/** Pause presentation only; the caller keeps receiving live backend state. */
export function useRetainedSnapshot<T>(value: T, paused: boolean, identity: unknown): T {
  const snapshot = useRef({ identity, value });
  if (!paused || snapshot.current.identity !== identity) snapshot.current = { identity, value };
  return snapshot.current.value;
}
