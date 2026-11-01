import { useEffect, useRef, useState } from 'react';
import { useBridgeContextOrNull } from '@/contexts/BridgeContext';
import { MessageType, isEngineEventEnvelope, type ChildSessionRow } from '@/shared';

const REFRESH_DELAY_MS = 300;
/** A Claude Code or ACP chat says nothing when it starts a subagent; asked while it runs. */
const RUNNING_POLL_MS = 3000;

/** The chats one conversation started, kept current while the rail shows them. */
export function useChildSessions(
  workingDir: string | null | undefined,
  sessionId: string,
  enabled: boolean,
  running: boolean,
): readonly ChildSessionRow[] {
  const bridge = useBridgeContextOrNull();
  const send = bridge?.send;
  const subscribe = bridge?.subscribe;
  const connected = bridge?.isConnected !== false;
  const [rows, setRows] = useState<readonly ChildSessionRow[]>([]);
  const refreshRef = useRef<() => void>(() => {});

  useEffect(() => {
    if (!enabled || !workingDir || !send || !subscribe || !connected) return;
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () => {
      Promise.resolve(send<{ sessions?: ChildSessionRow[] }>(MessageType.GET_CHILD_SESSIONS, { workingDir, sessionId }))
        .then((response) => { if (alive && Array.isArray(response?.sessions)) setRows(response.sessions); })
        .catch((error) => { console.warn('[useChildSessions] GET_CHILD_SESSIONS failed', error); });
    };
    const refresh = () => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(load, REFRESH_DELAY_MS);
    };
    refreshRef.current = refresh;
    load();
    const offTasks = subscribe(MessageType.TASK_QUEUE_CHANGED, refresh);
    const offSessions = subscribe(MessageType.SESSIONS_UPDATED, refresh);
    const offEvents = subscribe(MessageType.ENGINE_EVENT, (message) => {
      if (isEngineEventEnvelope(message.payload) && message.payload.event.type.startsWith('delegation_')) refresh();
    });
    return () => {
      alive = false;
      if (timer) clearTimeout(timer);
      offTasks();
      offSessions();
      offEvents();
    };
  }, [enabled, workingDir, sessionId, send, subscribe, connected]);

  useEffect(() => {
    if (!enabled || !running) return;
    const interval = setInterval(() => refreshRef.current(), RUNNING_POLL_MS);
    return () => clearInterval(interval);
  }, [enabled, running]);

  return enabled ? rows : [];
}
