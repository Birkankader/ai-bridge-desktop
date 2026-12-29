import { useDeferredValue, useEffect, useMemo, useRef } from 'react';
import { syncSessionChanges } from '@/components/ReviewSheet/reviewSheetStore';
import type { LoadedMessageDto } from '@/types';
import { computeSessionChanges, type SessionFileChange } from './sessionChanges';

function same(left: readonly SessionFileChange[], right: readonly SessionFileChange[]): boolean {
  return left.length === right.length && left.every((change, index) => {
    const other = right[index];
    return change.path === other.path && change.added === other.added && change.removed === other.removed
      && change.status === other.status && change.toolUseIds.length === other.toolUseIds.length
      && change.toolUseIds.every((id, at) => id === other.toolUseIds[at]);
  });
}

/**
 * The files this conversation has changed, kept current as messages stream in.
 *
 * Streaming replaces the message array on every frame, but the answer almost
 * never changes with it, so the previous array is handed back while the content
 * is equal: the bar and anything memoised on it stay put. The scan itself runs
 * at a lower priority than the frame that caused it.
 *
 * A review open beside the chat keeps up with it: the list moves, the view and the file stay.
 *
 * @param settled true when no reply is running or waiting, so a call that never
 *   got a result counts as rejected instead of pending
 */
export function useSessionChanges(messages: readonly LoadedMessageDto[], settled: boolean): readonly SessionFileChange[] {
  const deferred = useDeferredValue(messages);
  const computed = useMemo(() => computeSessionChanges(deferred, { settled }), [deferred, settled]);
  const kept = useRef(computed);
  if (kept.current !== computed && !same(kept.current, computed)) kept.current = computed;
  const changes = kept.current;
  useEffect(() => {
    syncSessionChanges([...changes]);
  }, [changes]);
  return changes;
}
