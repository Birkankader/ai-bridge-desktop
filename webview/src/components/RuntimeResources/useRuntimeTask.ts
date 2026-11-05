import { useCallback, useEffect, useMemo, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type HeldMessage, type QueuedMessage, type RuntimeTaskSnapshot } from '@/shared';

export function useRuntimeTask(sessionId: string | null) {
  const { send, subscribe, isConnected } = useBridgeContext();
  const [snapshot, setSnapshot] = useState<RuntimeTaskSnapshot>({ limit: 2, tasks: [] });
  const [queuedMessages, setQueuedMessages] = useState<QueuedMessage[]>([]);
  // Built-in chat only: what waited when AI Bridge last closed. Nothing sends these by itself.
  const [heldMessages, setHeldMessages] = useState<HeldMessage[]>([]);
  // Set when GET_RUNTIME_TASKS fails: the queue shown may be stale.
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  useEffect(() => {
    if (!isConnected) {
      // The connection banner owns that state; do not stack a second error on it.
      setLoadError(null);
      return;
    }
    let alive = true;
    // Another chat has its own held messages; they arrive with this chat's tasks.
    setHeldMessages([]);
    let revision = 0;
    let restoring = true;
    let latestTasks: RuntimeTaskSnapshot['tasks'] | undefined;
    const received = new Map<string, QueuedMessage>();
    const unsubscribeMessages = subscribe(MessageType.USER_MESSAGE_BROADCAST, (message) => {
      const queued = message.payload as unknown as QueuedMessage & { deliveryState?: string };
      if (queued?.sessionId !== sessionId || !queued.userMessageId || queued.deliveryState !== 'queued') return;
      if (restoring) received.set(queued.userMessageId, queued);
      setQueuedMessages(previous => [...previous.filter(item => item.userMessageId !== queued.userMessageId), queued]);
    });
    const unsubscribeHeld = subscribe(MessageType.NATIVE_HELD_MESSAGES, (message) => {
      const payload = message.payload as unknown as { sessionId?: string; heldMessages?: HeldMessage[] } | undefined;
      if (payload?.sessionId === sessionId && Array.isArray(payload.heldMessages)) setHeldMessages(payload.heldMessages);
    });
    const unsubscribe = subscribe(MessageType.TASK_QUEUE_CHANGED, (message) => {
      revision++;
      if (Array.isArray(message.payload?.tasks)) {
        const next = message.payload as unknown as RuntimeTaskSnapshot;
        latestTasks = next.tasks;
        setSnapshot(next);
        const ids = new Set(next.tasks.map(task => task.userMessageId));
        setQueuedMessages(previous => previous.every(item => ids.has(item.userMessageId)) ? previous : previous.filter(item => ids.has(item.userMessageId)));
      }
    });
    // Every task belongs to a session, so without one (a new chat, the project
    // selector, a diff window) the reply could only be empty. The subscriptions
    // above stay: a first message queued before its session id lands is a push.
    if (!sessionId) {
      restoring = false;
      return () => { alive = false; unsubscribe(); unsubscribeMessages(); unsubscribeHeld(); };
    }
    void send<RuntimeTaskSnapshot & { queuedMessages?: QueuedMessage[]; heldMessages?: HeldMessage[] }>(MessageType.GET_RUNTIME_TASKS, { sessionId }).then((result) => {
      if (alive) setLoadError(null);
      if (alive) setHeldMessages(Array.isArray(result?.heldMessages) ? result.heldMessages : []);
      if (alive && revision === 0 && Array.isArray(result?.tasks)) setSnapshot(result);
      if (alive && Array.isArray(result?.queuedMessages)) {
        const restored = new Map(result.queuedMessages.map(item => [item.userMessageId, item]));
        for (const [id, item] of received) restored.set(id, item);
        const ids = new Set((latestTasks ?? result.tasks).map(task => task.userMessageId));
        setQueuedMessages([...restored.values()].filter(item => ids.has(item.userMessageId)));
      }
    }).catch((error) => {
      if (!alive) return;
      console.warn('[useRuntimeTask] GET_RUNTIME_TASKS failed', error);
      setLoadError(error instanceof Error ? error.message : String(error));
    }).finally(() => { restoring = false; received.clear(); });
    return () => { alive = false; unsubscribe(); unsubscribeMessages(); unsubscribeHeld(); };
  }, [isConnected, send, subscribe, sessionId, reloadToken]);
  const reloadRuntimeTasks = useCallback(() => { setLoadError(null); setReloadToken(n => n + 1); }, []);
  const tasks = useMemo(() => snapshot.tasks.filter((task) => task.sessionId === sessionId), [snapshot.tasks, sessionId]);
  const pendingTasks = useMemo(() => tasks.filter(item => item.state === 'queued' && item.userMessageId), [tasks]);
  const task = tasks.find((item) => item.state !== 'queued') ?? tasks[0] ?? null;
  const pendingTask = tasks.find(item => item.state === 'queued' && item.userMessageId && !item.steering)
    ?? tasks.find(item => item.state === 'queued' && item.userMessageId) ?? null;
  return {
    task, pendingTask, pendingTasks, queuedMessages, heldMessages,
    changedTask: snapshot.changedTask?.sessionId === sessionId ? snapshot.changedTask : null,
    loadError, reloadRuntimeTasks,
  };
}
