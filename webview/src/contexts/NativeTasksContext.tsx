import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useBridgeContext } from './BridgeContext';
import { useSessionContext } from './SessionContext';
import { useSettings } from './SettingsContext';
import { resolveChatHarness } from '@/hooks/useChatHarness';
import { SettingKey } from '@/types/settings';
import { isEngineEventEnvelope, isNativeTaskTerminal, MessageType, type EngineEventEnvelope, type NativeTask, type NativeTaskGroup, type NativeTaskMerge } from '@/shared';

export function mergeNativeTaskEvent(group: NativeTaskGroup | null, envelope: EngineEventEnvelope): NativeTaskGroup | null {
  const event = envelope.event;
  if (event.type === 'delegation_started' || event.type === 'delegation_group_updated' || event.type === 'delegation_finished') {
    const incoming = event.group;
    if (incoming.rootSessionId !== envelope.sessionId || incoming.rootRunId !== envelope.runId) return group;
    if (group && group.revision >= incoming.revision) return group;
    return incoming;
  }
  if (!group || group.rootSessionId !== envelope.sessionId || group.rootRunId !== envelope.runId || envelope.seq <= group.revision) return group;
  if (event.type !== 'delegation_task_updated') return group;
  const task = event.task;
  if (task.rootRunId !== group.rootRunId || task.rootSessionId !== group.rootSessionId) return group;
  return { ...group, revision: envelope.seq, tasks: [...group.tasks.filter(row => row.taskId !== task.taskId), task] };
}

/** The tools whose result changes the chat's merge record. */
const MERGE_TOOLS = new Set(['merge_task_results', 'apply_task_result']);

interface NativeTasksValue {
  group: NativeTaskGroup | null;
  /** The chat's last merge of task results, open or brought in. */
  merge: NativeTaskMerge | null;
  isNative: boolean;
  connected: boolean;
  runningCount: number;
  pending: NativeTask[];
  error: string;
  reload: () => void;
  cancel: (task: NativeTask) => Promise<void>;
  answer: (task: NativeTask, approved: boolean, network?: boolean, session?: boolean) => Promise<void>;
  /** Inspection selection never replaces the live group or permission authority. */
  inspectionRunId: string | null;
  inspectRun: (runId: string | null) => void;
}
const NativeTasksContext = createContext<NativeTasksValue | null>(null);

/** The root owns observation. Inspection never subscribes to, or sends a prompt to, a child. */
export function NativeTasksProvider({ children }: { children: ReactNode }) {
  const { send, subscribe, isConnected } = useBridgeContext();
  const { currentSessionId, currentSession, currentSessionHarness, workingDirectory } = useSessionContext();
  const { settings } = useSettings();
  const isNative = resolveChatHarness(currentSession, settings[SettingKey.HARNESS], currentSessionHarness) === 'native';
  const [state, setState] = useState<{ session: string | null; group: NativeTaskGroup | null }>({ session: null, group: null });
  const [merged, setMerged] = useState<{ session: string | null; merge: NativeTaskMerge | null }>({ session: null, merge: null });
  const [error, setError] = useState('');
  const [refresh, setRefresh] = useState(0);
  const [inspection, setInspection] = useState<{ scope: string; runId: string | null } | null>(null);
  const inspectionScope = `${workingDirectory}\0${currentSessionId}`;
  const inspectionRunId = inspection?.scope === inspectionScope ? inspection.runId : null;
  const inspectRun = useCallback((runId: string | null) => setInspection({ scope: inspectionScope, runId }), [inspectionScope]);
  const [authority, setAuthority] = useState(-1);
  const connection = useRef({ connected: isConnected, epoch: 0 });
  if (connection.current.connected !== isConnected) connection.current = { connected: isConnected, epoch: connection.current.epoch + 1 };
  const connectionEpoch = connection.current.epoch;
  const generation = useRef(0);
  const activeRun = useRef<string | null>(null);
  const [observedRun, setObservedRun] = useState<string | null>(null);
  const currentGroup = useRef<NativeTaskGroup | null>(null);
  const resolvedPermissions = useRef(new Set<string>());
  const withoutResolved = useCallback((incoming: NativeTaskGroup | null): NativeTaskGroup | null => incoming ? { ...incoming,
    tasks: incoming.tasks.map(task => task.pendingPermission && resolvedPermissions.current.has(`${task.rootSessionId}:${task.rootRunId}:${task.pendingPermission.requestId}`)
      ? { ...task, pendingPermission: undefined } : task) } : null, []);
  const group = state.session === currentSessionId && isNative ? state.group : null;
  const merge = merged.session === currentSessionId && isNative ? merged.merge : null;
  currentGroup.current = group;
  const reload = useCallback(() => setRefresh(value => value + 1), []);
  useEffect(() => {
    activeRun.current = null;
    setObservedRun(null);
    setState({ session: currentSessionId, group: null }); setError('');
    setMerged({ session: currentSessionId, merge: null });
  }, [currentSessionId, workingDirectory, isNative]);
  useEffect(() => {
    const token = ++generation.current;
    if (!isNative || !isConnected || !currentSessionId || !workingDirectory) return;
    let alive = true;
    let changes = 0;
    const unsubscribe = subscribe(MessageType.ENGINE_EVENT, message => {
      if (!isEngineEventEnvelope(message.payload) || message.payload.sessionId !== currentSessionId) return;
      const envelope = message.payload;
      if (envelope.event.type === 'turn_started') {
        changes++;
        activeRun.current = envelope.runId;
        setObservedRun(envelope.runId);
        // Keep the previous delegation inspectable until this run delegates.
        // Its old permission records are never authority for the new run.
        setState(previous => ({ session: currentSessionId, group: previous.group }));
        return;
      }
      if (activeRun.current && envelope.runId !== activeRun.current) return;
      // The merge record is the core's; a merge or an apply is read back from it.
      if (envelope.event.type === 'tool_result' && MERGE_TOOLS.has(String((envelope.event as { name?: unknown }).name))) {
        reload();
        return;
      }
      // The parent's own requests change the group's parent and total usage; the journal keeps no
      // copy of the group for them, so the live snapshot is asked for again.
      if ((envelope.event.type === 'provider_request' || envelope.event.type === 'usage') && currentGroup.current?.rootRunId === envelope.runId) {
        reload();
        return;
      }
      if (envelope.event.type.startsWith('delegation_')) {
        changes++;
        setState(previous => ({ session: currentSessionId, group: withoutResolved(mergeNativeTaskEvent(previous.group, envelope)) }));
        setAuthority(connectionEpoch);
        // Snapshots carry authoritative live permissions and aggregate budgets.
        reload();
      }
    });
    void send<{ group: NativeTaskGroup | null; merge?: NativeTaskMerge | null }>(MessageType.GET_NATIVE_TASKS, { workingDir: workingDirectory, rootSessionId: currentSessionId }).then(response => {
      if (!alive || token !== generation.current) return;
      setMerged({ session: currentSessionId, merge: response.merge ?? null });
      const incoming = response.group;
      if (incoming && (incoming.rootSessionId !== currentSessionId || (activeRun.current && incoming.rootRunId !== activeRun.current && currentGroup.current?.rootRunId === activeRun.current))) return;
      setState(previous => {
        if (previous.group && ((incoming && previous.group.revision > incoming.revision) || (!incoming && changes > 0))) return previous;
        return { session: currentSessionId, group: withoutResolved(incoming ?? null) };
      }); setAuthority(connectionEpoch); setError('');
    }).catch(reason => { if (alive) setError(String(reason instanceof Error ? reason.message : reason)); });
    const loaded = subscribe(MessageType.SESSION_LOADED, message => { if (message.payload?.sessionId === currentSessionId && !message.payload?.prepend) reload(); });
    return () => { alive = false; unsubscribe(); loaded(); };
  }, [send, subscribe, isConnected, isNative, currentSessionId, workingDirectory, refresh, reload, withoutResolved, connectionEpoch]);
  const scope = useCallback((task: NativeTask) => {
    const live = currentGroup.current;
    if (!isConnected || authority !== connectionEpoch || !workingDirectory || task.rootSessionId !== currentSessionId || live?.rootRunId !== task.rootRunId || (activeRun.current && activeRun.current !== task.rootRunId)) throw new Error('Task scope is no longer active');
    return { workingDir: workingDirectory, rootSessionId: task.rootSessionId, rootRunId: task.rootRunId, taskId: task.taskId };
  }, [isConnected, workingDirectory, currentSessionId, authority, connectionEpoch]);
  const cancel = useCallback(async (task: NativeTask) => {
    await send(MessageType.CANCEL_NATIVE_TASK, scope(task)); reload();
  }, [send, scope, reload]);
  const answer = useCallback(async (task: NativeTask, approved: boolean, network = false, session = false) => {
    const permission = task.pendingPermission;
    const live = currentGroup.current?.tasks.find(row => row.taskId === task.taskId);
    if (!permission || live?.pendingPermission?.requestId !== permission.requestId || live.status !== 'waiting_permission' || !['running', 'waiting'].includes(currentGroup.current!.status)) throw new Error('Permission is no longer active');
    await send(MessageType.ANSWER_NATIVE_TASK_PERMISSION, { ...scope(task), childSessionId: task.childSessionId,
      childRunId: task.childRunId, requestId: permission.requestId, toolCallId: permission.toolCallId, approved, ...(network ? { network: true } : {}), ...(session ? { session: true } : {}) });
    resolvedPermissions.current.add(`${task.rootSessionId}:${task.rootRunId}:${permission.requestId}`);
    setState(previous => previous.group?.rootRunId !== task.rootRunId ? previous : { ...previous, group: { ...previous.group,
      tasks: previous.group.tasks.map(row => row.taskId === task.taskId && row.pendingPermission?.requestId === permission.requestId ? { ...row, pendingPermission: undefined } : row) } });
    reload();
  }, [send, scope, reload]);
  const value = useMemo<NativeTasksValue>(() => ({ group, merge, isNative, connected: isConnected && authority === connectionEpoch, error, reload, cancel, answer, inspectionRunId, inspectRun,
    runningCount: group?.tasks.filter(task => !isNativeTaskTerminal(task.status)).length ?? 0,
    pending: isConnected && authority === connectionEpoch && group && ['running', 'waiting'].includes(group.status) && (!observedRun || group.rootRunId === observedRun) ? group.tasks.filter(task => task.pendingPermission && task.status === 'waiting_permission') : [],
  }), [group, merge, isNative, isConnected, error, reload, cancel, answer, authority, connectionEpoch, observedRun, inspectionRunId, inspectRun]);
  return <NativeTasksContext.Provider value={value}>{children}</NativeTasksContext.Provider>;
}

export function useNativeTasks() { return useContext(NativeTasksContext); }
