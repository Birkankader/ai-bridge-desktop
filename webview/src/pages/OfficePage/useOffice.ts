import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import type { OfficeView } from './officeTypes';

export interface OfficeChange {
  enabled?: boolean;
  /** An address of the user's own; `null` goes back to the built-in one. */
  url?: string | null;
  /** The user saw the notice. */
  informed?: boolean;
}

export interface UseOffice {
  /** The core's view, or `null` until it answers. */
  view: OfficeView | null;
  /** Why the last read or change failed. */
  error: string | null;
  /** Change the office's settings; resolves to the new view, rejects with the reason. */
  update: (change: OfficeChange) => Promise<OfficeView>;
}

function isView(value: unknown): value is OfficeView {
  return typeof value === 'object' && value !== null && 'me' in value && 'status' in value;
}

/**
 * The office as the core has it: read once with `GET_OFFICE`, then kept current by
 * `OFFICE_CHANGED`. The page, its notice and the Settings rows each use it.
 */
export function useOffice(): UseOffice {
  const { send, subscribe, isConnected } = useBridge();
  const [view, setView] = useState<OfficeView | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!isConnected) return undefined;
    let live = true;
    send<unknown>(MessageType.GET_OFFICE).then(
      answer => {
        if (!live) return;
        if (isView(answer)) {
          setView(answer);
          setError(null);
        }
      },
      (reason: unknown) => {
        if (live) setError(reason instanceof Error ? reason.message : String(reason));
      },
    );
    const unsubscribe = subscribe(MessageType.OFFICE_CHANGED, message => {
      if (isView(message.payload)) setView(message.payload);
    });
    return () => {
      live = false;
      unsubscribe();
    };
  }, [isConnected, send, subscribe]);

  const update = useCallback(async (change: OfficeChange) => {
    try {
      const answer = await send<unknown>(MessageType.UPDATE_OFFICE, { ...change });
      if (!isView(answer)) throw new Error('office');
      setView(answer);
      setError(null);
      return answer;
    } catch (reason) {
      const message = reason instanceof Error ? reason.message : String(reason);
      setError(message);
      throw new Error(message, { cause: reason });
    }
  }, [send]);

  return { view, error, update };
}
