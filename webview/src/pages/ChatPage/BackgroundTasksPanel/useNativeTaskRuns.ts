import { useEffect, useMemo, useState } from 'react';
import { useChatStreamMessages } from '@/contexts/ChatStreamContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { MessageType, type NativeTaskGroup } from '@/shared';

/** Discover owned run identities from the intact root journal; never treat its permissions as live. */
export function useNativeTaskRuns(latest: NativeTaskGroup | null) {
  const messages = useChatStreamMessages();
  const { currentSessionId } = useSessionContext();
  return useMemo(() => {
    const runs = new Map<string, { runId: string; createdAt: string; taskIds: Set<string>; seq: number }>();
    for (const frame of messages.flatMap(message => message.nativeEvents ?? [])) {
      if (frame.sessionId !== currentSessionId || !['delegation_started', 'delegation_group_updated', 'delegation_task_accepted', 'delegation_task_updated', 'delegation_results', 'delegation_finished', 'delegation_uncertain'].includes(frame.event.type)) continue;
      const event = frame.event;
      if ('group' in event && (event.group.rootSessionId !== currentSessionId || event.group.rootRunId !== frame.runId)) continue;
      const tasks = 'group' in event ? event.group.tasks : 'task' in event ? [event.task] : event.type === 'delegation_results' ? event.results : [];
      if (tasks.some(task => task.rootSessionId !== currentSessionId || task.rootRunId !== frame.runId)) continue;
      const run = runs.get(frame.runId) ?? { runId: frame.runId, createdAt: frame.timestamp, taskIds: new Set<string>(), seq: frame.seq };
      for (const task of tasks) run.taskIds.add(task.taskId);
      runs.set(frame.runId, run);
    }
    if (latest) {
      const run = runs.get(latest.rootRunId) ?? { runId: latest.rootRunId, createdAt: latest.tasks[0]?.createdAt ?? '', taskIds: new Set<string>(), seq: latest.revision };
      for (const task of latest.tasks) run.taskIds.add(task.taskId);
      runs.set(latest.rootRunId, run);
    }
    return [...runs.values()].sort((a, b) => b.seq - a.seq).map(run => ({ runId: run.runId, createdAt: run.createdAt, count: run.taskIds.size }));
  }, [messages, currentSessionId, latest]);
}

/** A historical read has its own identity and lifecycle; it cannot overwrite live state. */
export function useHistoricalNativeTaskGroup(runId: string | null) {
  const { send } = useBridgeContext();
  const { currentSessionId, workingDirectory } = useSessionContext();
  const key = `${workingDirectory}\0${currentSessionId}\0${runId}`;
  const [state, setState] = useState<{ key: string; group: NativeTaskGroup | null; error: string } | null>(null);
  useEffect(() => {
    if (!runId || !currentSessionId || !workingDirectory) return;
    let alive = true;
    void send<{ group: NativeTaskGroup | null }>(MessageType.GET_NATIVE_TASKS, { workingDir: workingDirectory, rootSessionId: currentSessionId, rootRunId: runId }).then(response => {
      if (!alive) return;
      const group = response.group;
      if (group && (group.rootSessionId !== currentSessionId || group.rootRunId !== runId)) throw new Error('Task history scope no longer matches');
      setState({ key, group, error: '' });
    }).catch(reason => { if (alive) setState({ key, group: null, error: reason instanceof Error ? reason.message : String(reason) }); });
    return () => { alive = false; };
  }, [send, currentSessionId, workingDirectory, runId, key]);
  return { group: state?.key === key ? state.group : null, error: state?.key === key ? state.error : '', loading: !!runId && state?.key !== key };
}
