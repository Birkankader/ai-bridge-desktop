import { useCallback, useEffect, useState } from 'react';
import { useBridge } from '@/hooks/useBridge';
import { MessageType } from '@/shared';
import type { MailView } from './mailTypes';

export interface MailChange {
  enabled?: boolean;
  everyMinutes?: number;
}

export interface UseMail {
  /** The core's view, or `null` until it answers. */
  view: MailView | null;
  /** Why the last read or change failed. */
  error: string | null;
  update: (change: MailChange) => Promise<void>;
  /** Read the inbox now; what is found follows as a change of the view. */
  check: () => Promise<void>;
  /** Take a mail off the waiting list, or put it back. */
  setDone: (id: string, done: boolean) => Promise<void>;
  /** Show the mail in Outlook, on the computer; false while Outlook is not running. */
  open: (id: string) => Promise<boolean>;
}

function isView(value: unknown): value is MailView {
  return typeof value === 'object' && value !== null && 'supported' in value && 'mails' in value;
}

/**
 * The mail as the core has it: read once with `GET_MAIL`, then kept current by `MAIL_CHANGED`. The
 * page, the rail's row and the palette each use it.
 */
export function useMail(): UseMail {
  const { send, subscribe, isConnected } = useBridge();
  const [view, setView] = useState<MailView | null>(null);
  const [error, setError] = useState<string | null>(null);

  /** Sends one request; its answer, when it is a view, is the page's. A failure is kept to be shown. */
  const ask = useCallback(async (type: MessageType, payload: Record<string, unknown>): Promise<unknown> => {
    try {
      const answer = await send<unknown>(type, payload);
      if (isView(answer)) setView(answer);
      setError(null);
      return answer;
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      return undefined;
    }
  }, [send]);

  useEffect(() => {
    if (!isConnected) return undefined;
    void ask(MessageType.GET_MAIL, {});
    return subscribe(MessageType.MAIL_CHANGED, message => {
      if (isView(message.payload)) setView(message.payload);
    });
  }, [isConnected, ask, subscribe]);

  return {
    view,
    error,
    update: useCallback(async change => { await ask(MessageType.UPDATE_MAIL, { ...change }); }, [ask]),
    check: useCallback(async () => { await ask(MessageType.CHECK_MAIL, {}); }, [ask]),
    setDone: useCallback(async (id, done) => { await ask(MessageType.SET_MAIL_DONE, { id, done }); }, [ask]),
    open: useCallback(async id => {
      const answer = await ask(MessageType.OPEN_MAIL, { id });
      // A failure is the hook's error already; only Outlook's own "not running" is the caller's to say.
      return (answer as { opened?: unknown } | undefined)?.opened !== false;
    }, [ask]),
  };
}
