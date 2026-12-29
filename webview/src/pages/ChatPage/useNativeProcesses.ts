import { useCallback, useEffect, useMemo, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useSessionContext } from '@/contexts/SessionContext';
import { MessageType } from '@/shared';

export interface NativeProcess {
  processId: string;
  command: string;
  cwd: string;
  shell: string;
  startedAt: string;
  running: boolean;
  stopped: boolean;
  exitCode: number | null;
  bytes: number;
  outputCap: number;
}

interface ListAnswer {
  sessionId?: string;
  processes?: NativeProcess[];
}

/**
 * The commands the agent left running in the chat on screen, and how to stop one. The list is the
 * core's: loaded once when a chat opens and pushed when a process starts or ends. [active] is false
 * for a chat of another agent, which has none.
 */
export function useNativeProcesses(active = true): {
  sessionId: string | null;
  running: NativeProcess[];
  stop: (process: NativeProcess) => Promise<void>;
} {
  const { send, subscribe } = useBridgeContext();
  const { currentSessionId } = useSessionContext();
  const sessionId = active ? currentSessionId : null;
  const [processes, setProcesses] = useState<NativeProcess[]>([]);

  useEffect(() => {
    if (!sessionId) {
      setProcesses([]);
      return undefined;
    }
    let live = true;
    void send<ListAnswer>(MessageType.GET_NATIVE_PROCESSES, { sessionId })
      .then((answer) => {
        if (live) setProcesses(answer?.processes ?? []);
      })
      .catch(() => undefined);
    const unsubscribe = subscribe(MessageType.NATIVE_PROCESSES, (message) => {
      const payload = (message.payload ?? {}) as ListAnswer;
      if (payload.sessionId !== sessionId) return;
      setProcesses(payload.processes ?? []);
    });
    return () => {
      live = false;
      unsubscribe();
    };
  }, [sessionId, send, subscribe]);

  const running = useMemo(() => processes.filter((process) => process.running), [processes]);
  const stop = useCallback(async (process: NativeProcess) => {
    if (!sessionId) return;
    await send(MessageType.STOP_NATIVE_PROCESS, { sessionId, processId: process.processId });
  }, [sessionId, send]);
  return { sessionId, running, stop };
}
