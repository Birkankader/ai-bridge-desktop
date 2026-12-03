import { useCallback, useEffect, useRef } from 'react';
import { MessageType } from '@/shared';
import type { QueuedMessage, RuntimeTask, RuntimeTaskSnapshot } from '@/shared/runtime-resources';
import { restoreToComposer } from '@/pages/ChatPage/ChatInput/composerEvents';

/** How long a Stop waits for its messages to settle before it gives up on the rest. */
export const STOPPED_RETURN_TIMEOUT_MS = 30_000;

interface Returned {
  text: string;
  attachments: unknown[];
}

/** What a Stop pressed in a chat may hand back to its composer. */
export interface StoppedMessages {
  sessionId: string;
  workingDir: string;
  /** The messages Stop ended, in the order they were sent: the running turn first, then the queue. */
  ids: string[];
  /** The queued ones as the window holds them; a cancelled one comes back exactly so. */
  queued: QueuedMessage[];
}

interface Tracker extends StoppedMessages {
  /** Per message id: `undefined` while it waits, `null` when nothing comes back, else what does. */
  settled: Map<string, Returned | null | undefined>;
  timer: ReturnType<typeof setTimeout>;
}

interface StopBridge {
  send: <T = unknown>(type: MessageType, payload?: Record<string, unknown>) => Promise<T>;
  subscribe: (type: MessageType, handler: (message: { payload?: Record<string, unknown> }) => void) => () => void;
}

/**
 * Stop before a reply puts the message back in the composer, as Escape before a reply does in the
 * CLI. A message still waiting in the queue is cancelled by the Stop and comes back as it was
 * queued; the running turn is taken back by the core (`WITHDRAW_STOPPED_MESSAGE`) only when it ends
 * cancelled with nothing from the model, and the core answers its text and attachments. A turn the
 * model had answered stays in the transcript and nothing comes back for it. Everything returns at
 * once, in the order it was sent, first in the draft.
 */
export function useStoppedMessageReturn(bridge: StopBridge) {
  const trackerRef = useRef<Tracker | null>(null);

  const flush = useCallback((tracker: Tracker, force: boolean) => {
    if (trackerRef.current !== tracker) return;
    if (!force && [...tracker.settled.values()].some(value => value === undefined)) return;
    clearTimeout(tracker.timer);
    trackerRef.current = null;
    const returned = tracker.ids
      .map(id => tracker.settled.get(id))
      .filter((value): value is Returned => !!value && (!!value.text.trim() || value.attachments.length > 0));
    if (!returned.length) return;
    restoreToComposer({
      sessionId: tracker.sessionId,
      text: returned.map(value => value.text).filter(text => text.trim()).join('\n\n'),
      attachments: returned.flatMap(value => value.attachments),
    });
  }, []);

  const settle = useCallback((tracker: Tracker, id: string, value: Returned | null) => {
    if (trackerRef.current !== tracker || tracker.settled.get(id) !== undefined) return;
    tracker.settled.set(id, value);
    flush(tracker, false);
  }, [flush]);

  const onTaskChanged = useCallback((task: RuntimeTask) => {
    const tracker = trackerRef.current;
    const id = task.userMessageId;
    if (!tracker || !id || task.sessionId !== tracker.sessionId || !tracker.settled.has(id)) return;
    if (tracker.settled.get(id) !== undefined) return;
    if (task.state === 'completed' || task.state === 'failed') {
      settle(tracker, id, null);
      return;
    }
    if (task.state !== 'cancelled') return;
    const queued = tracker.queued.find(message => message.userMessageId === id);
    if (queued && !task.startedAt) {
      settle(tracker, id, { text: queued.content ?? '', attachments: queued.attachments ?? [] });
      return;
    }
    // It started: only the core can tell whether the model had answered anything.
    bridge.send<{ content?: unknown; attachments?: unknown }>(MessageType.WITHDRAW_STOPPED_MESSAGE, {
      sessionId: tracker.sessionId,
      workingDir: tracker.workingDir,
      messageId: id,
    }).then((answer) => {
      settle(tracker, id, {
        text: typeof answer?.content === 'string' ? answer.content : '',
        attachments: Array.isArray(answer?.attachments) ? answer.attachments : [],
      });
    }, (reason) => {
      // The reply had begun, or the chat is not the built-in agent's: the message stays where it is.
      console.info('[useStoppedMessageReturn] The stopped message stays in the chat:', reason);
      settle(tracker, id, null);
    });
  }, [bridge, settle]);

  useEffect(() => bridge.subscribe(MessageType.TASK_QUEUE_CHANGED, (message) => {
    const changed = (message.payload as RuntimeTaskSnapshot | undefined)?.changedTask;
    if (changed) onTaskChanged(changed);
  }), [bridge, onTaskChanged]);

  useEffect(() => () => {
    if (trackerRef.current) clearTimeout(trackerRef.current.timer);
    trackerRef.current = null;
  }, []);

  /** Watch what a Stop ended. A later Stop in the same chat adds to it; one in another chat replaces it. */
  const track = useCallback((stopped: StoppedMessages) => {
    const current = trackerRef.current;
    if (current && current.sessionId === stopped.sessionId) {
      for (const id of stopped.ids) {
        if (!current.settled.has(id)) {
          current.ids.push(id);
          current.settled.set(id, undefined);
        }
      }
      for (const message of stopped.queued) {
        if (!current.queued.some(known => known.userMessageId === message.userMessageId)) current.queued.push(message);
      }
      return;
    }
    if (current) flush(current, true);
    if (!stopped.ids.length) return;
    const tracker: Tracker = {
      ...stopped,
      ids: [...stopped.ids],
      queued: [...stopped.queued],
      settled: new Map(stopped.ids.map(id => [id, undefined])),
      timer: setTimeout(() => flush(tracker, true), STOPPED_RETURN_TIMEOUT_MS),
    };
    trackerRef.current = tracker;
  }, [flush]);

  /** A message that will not end through the queue after all (its send was refused): nothing comes back for it. */
  const drop = useCallback((sessionId: string, id: string) => {
    const tracker = trackerRef.current;
    if (tracker?.sessionId === sessionId) settle(tracker, id, null);
  }, [settle]);

  return { track, drop };
}
