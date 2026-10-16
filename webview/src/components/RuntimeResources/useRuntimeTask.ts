import { useEffect, useMemo, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type QueuedMessage, type RuntimeTaskSnapshot } from '@/shared';

export function useRuntimeTask(sessionId: string | null) {
  const { send, subscribe, isConnected } = useBridgeContext();
  const [snapshot, setSnapshot] = useState<RuntimeTaskSnapshot>({ limit: 2, tasks: [] });
  const [queuedMessages, setQueuedMessages] = useState<QueuedMessage[]>([]);
  useEffect(() => {
    if (!isConnected) return;
    let alive = true;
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
    void send<RuntimeTaskSnapshot & { queuedMessages?: QueuedMessage[] }>(MessageType.GET_RUNTIME_TASKS, { sessionId }).then((result) => {
      if (alive && revision === 0 && Array.isArray(result?.tasks)) setSnapshot(result);
      if (alive && Array.isArray(result?.queuedMessages)) {
        const restored = new Map(result.queuedMessages.map(item => [item.userMessageId, item]));
        for (const [id, item] of received) restored.set(id, item);
        const ids = new Set((latestTasks ?? result.tasks).map(task => task.userMessageId));
        setQueuedMessages([...restored.values()].filter(item => ids.has(item.userMessageId)));
      }
    }).catch(() => {}).finally(() => { restoring = false; received.clear(); });
    return () => { alive = false; unsubscribe(); unsubscribeMessages(); };
  }, [isConnected, send, subscribe, sessionId]);
  const tasks = useMemo(() => snapshot.tasks.filter((task) => task.sessionId === sessionId), [snapshot.tasks, sessionId]);
  const pendingTasks = useMemo(() => tasks.filter(item => item.state === 'queued' && item.userMessageId), [tasks]);
  const task = tasks.find((item) => item.state !== 'queued') ?? tasks[0] ?? null;
  const pendingTask = tasks.find(item => item.state === 'queued' && item.userMessageId && !item.steering)
    ?? tasks.find(item => item.state === 'queued' && item.userMessageId) ?? null;
  return { task, pendingTask, pendingTasks, queuedMessages, changedTask: snapshot.changedTask?.sessionId === sessionId ? snapshot.changedTask : null };
}
