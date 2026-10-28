import { useEffect, useState } from 'react';
import { useBridge } from './useBridge';
import { useWorkingDirOrNull } from '@/contexts/WorkingDirContext';
import { MessageType } from '@/shared';

interface BackgroundTaskOutputState {
  text: string;
  truncated: boolean;
  loading: boolean;
}

const INITIAL_STATE: BackgroundTaskOutputState = { text: '', truncated: false, loading: true };

/**
 * Live-subscribe to a background Bash task's raw output log (issue #347
 * follow-up: task_type 'local_bash' has no agents to show a transcript for).
 *
 * Push, not poll: the CLI has no event for "a task's log grew a line", so
 * unlike a workflow agent's transcript (refetched off WORKFLOW_PROGRESS), a
 * client-side interval was the only way to approximate live for a plain Bash
 * task — this instead asks the backend to `fs.watch` the file and push
 * BACKGROUND_TASK_OUTPUT_CHANGED, so there is nothing to fetch and no timer
 * ticking while nothing has changed.
 */
export function useBackgroundTaskOutput(outputFile: string | undefined) {
  const { isConnected, sendRaw, subscribe } = useBridge();
  // The project this window works in: the backend only allows a file under that project's Claude
  // config directory (or the temp directory the CLI writes task logs to), and each project may set
  // its own CLAUDE_CONFIG_DIR. Without it the backend reads the global one.
  const workingDir = useWorkingDirOrNull()?.workingDirectory ?? undefined;
  const [state, setState] = useState<BackgroundTaskOutputState>(INITIAL_STATE);

  useEffect(() => {
    if (!outputFile) {
      setState(INITIAL_STATE);
      return;
    }
    // The backend drops watches with the socket, so watch again after every reconnect:
    // this effect re-runs when `isConnected` flips back, resets to loading and takes a
    // fresh snapshot. While the connection is down keep the last output on screen — a
    // disconnect must not blank it.
    if (!isConnected) return;
    setState(INITIAL_STATE);
    let endOffset: number | undefined;
    const watch = { outputFile, ...(workingDir ? { workingDir } : {}) };

    const unsubscribe = subscribe(MessageType.BACKGROUND_TASK_OUTPUT_CHANGED, (message) => {
      const payload = message.payload as { outputFile?: string; text?: string; truncated?: boolean; kind?: string; offset?: number; endOffset?: number } | undefined;
      if (payload?.outputFile !== outputFile) return; // another watched task's update
      if (payload.kind === 'append' && payload.offset !== endOffset) {
        // A replacement subscription/reconnect needs a snapshot, never append
        // into an unrelated generation or silently duplicate a byte range.
        sendRaw(MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT, { outputFile });
        sendRaw(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, watch);
        return;
      }
      endOffset = payload.endOffset;
      setState(previous => {
        const text = payload.kind === 'append' ? previous.text + (payload.text ?? '') : payload.text ?? '';
        const start = Math.max(0, text.length - 200_000);
        return {
          text: text.slice(start + (start && /[\uDC00-\uDFFF]/.test(text[start]) ? 1 : 0)),
          truncated: !!payload.truncated || text.length > 200_000,
          loading: false,
        };
      });
    });

    sendRaw(MessageType.WATCH_BACKGROUND_TASK_OUTPUT, watch);

    return () => {
      unsubscribe();
      sendRaw(MessageType.UNWATCH_BACKGROUND_TASK_OUTPUT, { outputFile });
    };
  }, [outputFile, workingDir, isConnected, sendRaw, subscribe]);

  return state;
}
