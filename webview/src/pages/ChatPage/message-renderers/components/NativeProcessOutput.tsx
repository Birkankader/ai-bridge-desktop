import { useEffect, useState } from 'react';
import { useBridgeContext } from '@/contexts/BridgeContext';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { useTranslation } from '@/i18n';
import { MessageType } from '@/shared';
import { NativeOutputPane } from './NativeOutputPane';

/** How much of a background process's output the pane holds; the whole output stays in its log. */
const TAIL_BYTES = 256 * 1024;
const POLL_MS = 1000;

interface ProcessOutput {
  data?: string;
  cursor?: number;
  bytes?: number;
  running?: boolean;
  hasMore?: boolean;
}

/**
 * The output of a process the agent left running, or that has ended: the log is read from where the
 * pane last stopped, once a second while the process runs. A log longer than the pane holds starts
 * near its end.
 */
export function NativeProcessOutput({ sessionId, processId }: { sessionId?: string; processId: string }) {
  const { t } = useTranslation('chat');
  const { send } = useBridgeContext();
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? null;
  const [output, setOutput] = useState('');
  const [cut, setCut] = useState(false);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setOutput('');
    setCut(false);
    setFailed(false);
    if (!sessionId) return;
    let live = true;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let cursor = 0;
    let tail = '';
    const read = async () => {
      try {
        const answer = await send<ProcessOutput>(MessageType.READ_NATIVE_PROCESS_OUTPUT, {
          sessionId,
          processId,
          cursor,
          ...(workingDir ? { workingDir } : {}),
        });
        if (!live) return;
        const bytes = answer?.bytes ?? 0;
        const reached = answer?.cursor ?? cursor;
        if (bytes - reached > TAIL_BYTES) {
          // Reading all of it to keep the end would only be slow: go to the end.
          cursor = bytes - TAIL_BYTES;
          tail = '';
          setCut(true);
          timer = setTimeout(() => void read(), 0);
          return;
        }
        cursor = reached;
        tail = `${tail}${answer?.data ?? ''}`;
        if (tail.length > TAIL_BYTES) {
          tail = tail.slice(tail.length - TAIL_BYTES);
          setCut(true);
        }
        setOutput(tail);
        setFailed(false);
        if (answer?.hasMore) timer = setTimeout(() => void read(), 0);
        else if (answer?.running) timer = setTimeout(() => void read(), POLL_MS);
      } catch {
        // Opening the pane again tries again; a process this chat no longer has stays unavailable.
        if (live) setFailed(true);
      }
    };
    void read();
    return () => {
      live = false;
      if (timer !== undefined) clearTimeout(timer);
    };
  }, [sessionId, processId, workingDir, send]);

  if (failed && output === '') {
    return <p className="m-0 text-[0.9615rem] text-text-tertiary">{t('processes.outputUnavailable')}</p>;
  }
  if (output === '') {
    return <p className="m-0 text-[0.9615rem] text-text-tertiary">{t('processes.noOutput')}</p>;
  }
  return <NativeOutputPane text={output} label={cut ? t('processes.outputTail') : undefined} />;
}
