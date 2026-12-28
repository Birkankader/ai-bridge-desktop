import { useEffect, useMemo, useState } from 'react';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { MessageType, type RuntimeTask, type RuntimeTaskSnapshot } from '@/shared';
import type { RailSessionStatus } from './RailSessionRow';

const ACTIVE_STATES: ReadonlySet<RuntimeTask['state']> = new Set(['queued', 'starting', 'running', 'waiting', 'resuming', 'stopping']);

export interface RunningSession {
  status: Exclude<RailSessionStatus, null>;
  workingDir: string;
  /** When the task was started, in milliseconds. */
  createdAt: number;
}

/**
 * What every chat is doing, wherever it runs: a prompt given in another environment
 * goes on when the window moves away, and the rail is where the user sees that.
 * The task queue already pushes the whole list to every window, so this only listens.
 * Only the open chat can tell that it is waiting on a question of the CLI, and the
 * rail asks the conversation for that one; here "waiting" is a built-in agent's
 * pending approval.
 */
export function useRunningSessions(): ReadonlyMap<string, RunningSession> {
  const bridge = useBridgeContextOrNull();
  const send = bridge?.send;
  const subscribe = bridge?.subscribe;
  const [tasks, setTasks] = useState<readonly RuntimeTask[]>([]);

  useEffect(() => {
    if (!send || !subscribe) return;
    let alive = true;
    let pushed = false;
    const unsubscribe = subscribe(MessageType.TASK_QUEUE_CHANGED, (message) => {
      if (!alive || !Array.isArray(message.payload?.tasks)) return;
      pushed = true;
      setTasks(message.payload.tasks as RuntimeTask[]);
    });
    void send<RuntimeTaskSnapshot>(MessageType.GET_RUNTIME_TASKS, {}).then((snapshot) => {
      if (alive && !pushed && Array.isArray(snapshot?.tasks)) setTasks(snapshot.tasks);
    }).catch((error) => {
      // The rail just shows no activity: every other view of the tasks still has its own answer.
      console.warn('[useRunningSessions] GET_RUNTIME_TASKS failed', error);
    });
    return () => {
      alive = false;
      unsubscribe();
    };
  }, [send, subscribe]);

  return useMemo(() => {
    const running = new Map<string, RunningSession>();
    for (const task of tasks) {
      if (!ACTIVE_STATES.has(task.state)) continue;
      const waiting = (task.native?.pendingPermissionCount ?? 0) > 0;
      if (waiting || !running.has(task.sessionId)) {
        running.set(task.sessionId, { status: waiting ? 'waiting' : 'running', workingDir: task.workingDir, createdAt: task.createdAt });
      }
    }
    return running;
  }, [tasks]);
}
